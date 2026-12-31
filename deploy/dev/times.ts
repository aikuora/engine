// How long a builder waits for `aikuora dev`, measured on this machine: a new project until its
// first question, its first use of a tool, the same project opened again until it takes a message,
// and the first use of a tool then. It runs the published command, and the engine that command
// carries unless AIKUORA_DEV_ENGINE_IMAGES names other images, on projects of its own that it
// removes.
//
//   node deploy/dev/times.ts <aikuora> [rounds]
//
// It prints every round, and fails when the slowest is over its limit. The limits are for a Mac with
// an M4 Max, 4 processors and 8 GB for Docker, and nothing else running: elsewhere the figures say
// how the machine compares, and nothing more. A round that does not count goes first, so the images
// and the packages are downloaded.
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, loadavg } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as pause } from "node:timers/promises";

import { approveAll } from "./admin.ts";
import { Command } from "./command.ts";

const ROUNDS = 5;
/** The most each moment may take, in milliseconds. */
const LIMITS = {
  "new project, until its question": 20_000,
  "first use of a tool after the build": 1_000,
  "opened again, until it takes a message": 12_000,
  "first use of a tool after opening again": 3_000,
};
type Moment = keyof typeof LIMITS;
type Round = Record<Moment, number>;

/** How often the write that waits is looked for, and the longest it is waited for. */
const LOOK_MS = 200;
const WAITS_WITHIN_MS = 120_000;
const AGENT = "assistant";
/** How long each run that asked for a write took to have it wait for approval, oldest first, by the
 * database's clock. */
const WAITED = `SELECT extract(epoch FROM tree.created_at - run.created_at) * 1000 FROM interface_tree tree JOIN approval ON approval.id = tree.approval_id JOIN run ON run.id = approval.run_id ORDER BY tree.created_at`;

/** A project of this measure, in the home folder, where every Docker shares it. */
class Project {
  private readonly program: string;
  private readonly root: string;
  /** Where the command keeps its own files of the project. */
  private readonly kept: string;

  constructor(program: string, folder: string, template: string) {
    this.program = program;
    this.root = folder;
    this.kept = join(folder, "aikuora/.aikuora/dev");
    cpSync(template, folder, { recursive: true });
  }

  start(): Command {
    return new Command(this.program, this.root, process.env);
  }

  /** Where its engine answers, as the command remembers it. */
  at(): { platform: string; project: string } {
    const state = readFileSync(join(this.kept, "state.json"), "utf8");
    const { platform_port: port, project } = JSON.parse(state) as {
      platform_port: number;
      project: string;
    };
    return { platform: `http://localhost:${port}`, project };
  }

  /** What each write waited, in its engine's database. */
  private waited(): number[] {
    const file = join(this.kept, "compose.yaml");
    const listed = execFileSync("docker", ["compose", "ls", "--format", "json"], {
      encoding: "utf8",
    });
    const stacks = JSON.parse(listed) as { Name: string; ConfigFiles: string }[];
    const stack = stacks.find(({ ConfigFiles }) => ConfigFiles === file);
    if (stack === undefined) throw new Error(`Docker lists no engine of ${file}`);
    const psql = ["psql", "-U", "postgres", "-X", "-A", "-t", "-c", WAITED];
    const rows = execFileSync("docker", ["exec", `${stack.Name}-postgres-1`, ...psql], {
      encoding: "utf8",
    });
    return rows.split("\n").filter(Boolean).map(Number);
  }

  /** Has the agent ask for a write, in a session of its own; how long until it waits. */
  async write(command: Command): Promise<number> {
    const before = this.waited().length;
    command.send("say", { text: `/save {"text":"a record"}`, agent: AGENT });
    const until = Date.now() + WAITS_WITHIN_MS;
    while (Date.now() < until) {
      const took = this.waited()[before];
      if (took !== undefined) return took;
      await pause(LOOK_MS);
    }
    throw new Error("the write never waited for approval");
  }

  remove(): void {
    execFileSync(this.program, ["dev", "--reset"], { cwd: this.root, stdio: "ignore" });
  }
}

/** One project, made, used, closed, opened again and used again. */
async function measured(project: Project): Promise<Round> {
  let command = project.start();
  try {
    const asked = await command.until("the question", ({ method }) => method === "question");
    await approveAll(project.at());
    const used = await project.write(command);
    await command.stop();
    command = project.start();
    const listens = await command.until("the agent", ({ method }) => method === "agent");
    return {
      "new project, until its question": asked,
      "first use of a tool after the build": used,
      "opened again, until it takes a message": listens,
      "first use of a tool after opening again": await project.write(command),
    };
  } finally {
    await command.stop();
    project.remove();
  }
}

/** The default template, with the Node and the pnpm this repository pins. */
function template(program: string, folder: string): string {
  const made = join(folder, "template");
  mkdirSync(made, { recursive: true });
  execFileSync(program, ["init"], { cwd: made, stdio: "ignore" });
  const pins = readFileSync(resolve(import.meta.dirname, "../../.prototools"), "utf8");
  const tools = pins.split("\n").filter((line) => /^(node|pnpm) =/.test(line));
  writeFileSync(join(made, ".prototools"), `${tools.join("\n")}\n`);
  return made;
}

/** Prints the slowest of each moment beside its limit; whether every one is within it. */
function within(rounds: Round[]): boolean {
  const moments = Object.entries(LIMITS) as [Moment, number][];
  const told = moments.map(([moment, limit]) => {
    const took = rounds.map((round) => Math.round(round[moment]));
    return { moment, "each round, ms": took.join(" "), slowest: Math.max(...took), limit };
  });
  console.table(told);
  return told.every(({ slowest, limit }) => slowest <= limit);
}

async function main(program: string, count: number): Promise<void> {
  const folder = join(homedir(), `.aikuora-times-${process.pid}`);
  const rounds: Round[] = [];
  try {
    const copied = template(program, folder);
    for (let at = 0; at <= count; at += 1) {
      const load = loadavg().map((each) => each.toFixed(1));
      const round = await measured(new Project(program, join(folder, `${at}`), copied));
      console.log(at === 0 ? "does not count" : `round ${at}`, `load ${load.join(" ")}`, round);
      if (at > 0) rounds.push(round);
    }
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
  if (!within(rounds)) process.exitCode = 1;
}

const [program, count = `${ROUNDS}`] = process.argv.slice(2);
if (program === undefined) throw new Error("name the `aikuora` to measure");
await main(resolve(program), Number(count));
