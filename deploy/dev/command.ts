// `aikuora dev --stdio` as a program runs it for a person: one JSON message per line each way, each
// kept with the moment it came, so the time between two of them can be told.
import { spawn } from "node:child_process";
import type { ChildProcess } from "node:child_process";
import { createInterface } from "node:readline";

/** The longest any one message is waited for. */
const WITHIN_MS = 300_000;

export interface Message {
  readonly id?: number;
  readonly method?: string;
  readonly params?: Record<string, unknown>;
  readonly error?: unknown;
}

/** A run of the command in one project's folder. */
export class Command {
  /** Every message it said, oldest first. */
  readonly said: { readonly at: number; readonly message: Message }[] = [];
  private readonly started = performance.now();
  private readonly child: ChildProcess;
  private readonly ended: Promise<void>;
  /** Where the next message is looked for, and who waits for more to come. */
  private read = 0;
  private more: (() => void) | undefined;
  private asked = 0;

  constructor(program: string, folder: string, environment: NodeJS.ProcessEnv) {
    this.child = spawn(program, ["dev", "--stdio"], {
      cwd: folder,
      env: environment,
      stdio: ["pipe", "pipe", "inherit"],
    });
    const lines = this.child.stdout;
    if (lines === null) throw new Error("the command has no output");
    createInterface({ input: lines }).on("line", (line) => {
      this.hear(JSON.parse(line) as Message);
    });
    this.ended = new Promise((resolve) => this.child.once("close", () => resolve()));
    this.send("initialize", { versions: [1] });
  }

  private hear(message: Message): void {
    this.said.push({ at: performance.now() - this.started, message });
    this.more?.();
  }

  /** Asks for `method`; its answer is read as any other message is. */
  send(method: string, params: Record<string, unknown>): void {
    this.asked += 1;
    const request = { jsonrpc: "2.0", id: this.asked, method, params };
    this.child.stdin?.write(`${JSON.stringify(request)}\n`);
  }

  /** The next message `wanted` tells, after the last one waited for; the milliseconds from the
   * command's start until it came. */
  async until(what: string, wanted: (message: Message) => boolean): Promise<number> {
    const signal = AbortSignal.timeout(WITHIN_MS);
    const over = new Promise<string>((resolve) => {
      signal.addEventListener("abort", () => resolve(`${WITHIN_MS} ms passed`));
      void this.ended.then(() => resolve("the command ended"));
    });
    for (;;) {
      const next = this.said[this.read];
      if (next !== undefined) {
        this.read += 1;
        if (wanted(next.message)) return next.at;
        continue;
      }
      const more = new Promise<undefined>((resolve) => (this.more = () => resolve(undefined)));
      const why = await Promise.race([more, over]);
      if (why === undefined) continue;
      const last = JSON.stringify(this.said.slice(-5));
      throw new Error(`${what} never came: ${why}; the last it said: ${last}`);
    }
  }

  /** Ends its input, as whoever runs it does to stop its engine, and waits until it ended. */
  async stop(): Promise<number> {
    const asked = performance.now();
    this.child.stdin?.end();
    await this.ended;
    return performance.now() - asked;
  }
}
