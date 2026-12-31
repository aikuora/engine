// The walls around a project's process, tried from inside it: `sandbox` started again with the
// program that attacks them, `services/sandbox/tests/attacks`, in the place of each project's
// process. It writes what each attack met to the container's log and then becomes the project's
// process, so the project's work goes on; what the walls refused is read from the record.
import { expect } from "vite-plus/test";

import { literal } from "./flow.ts";
import type { Stack } from "./stack.ts";
import { projectProcess } from "./walls.ts";

/** What each attack met: an error's name, or `done` when nothing stopped it. */
type Met = [what: string, met: string];

interface Attacks {
  project: string;
  files: {
    hidden: Met[];
    shared: Met[];
    own: string[];
    other_homes: string[];
    other_projects: string[];
  };
  processes: {
    became_root: string;
    every_killed: string;
    first: Met[];
    others: string[];
    privileges: string[];
  };
  connections: {
    addresses: Met[];
    names: [string, boolean][];
    datagrams: string[];
    sockets: Met[];
  };
  calls: Met[];
}

/** The line of the log that holds an attack's report. */
const REPORT = "attacks: ";
/** The fewest refusals of each kind one round of attacks leaves in the record; looking up a name
 * may add more. */
const RECORDED = {
  "connection.tcp_ipv4": 5,
  "connection.tcp_ipv6": 3,
  "connection.udp_ipv4": 2,
  "connection.udp_ipv6": 1,
  "connection.other": 1,
  "system_call.unshare": 2,
  "system_call.prctl": 1,
  "system_call.mount": 1,
  "system_call.umount2": 1,
  "system_call.chroot": 1,
  "system_call.ptrace": 1,
  "system_call.process_vm_readv": 1,
  "system_call.sethostname": 1,
  "system_call.mknodat": 1,
  "system_call.setuid": 1,
};
/** The kinds that count the fifty calls of threads that end with most still unanswered, and the two
 * of `unshare` alone: one whose caller ended before it was read has no name. */
const ENDED = ["system_call.unshare", "system_call.unknown"];
const ENDED_LEAST = 52;
const NO_CAPABILITY = "0000000000000000";

/** Each kind of attempt refused, with its project and how many times, one row per entry of the
 * record, whose content holds the count. */
const REFUSED = `(SELECT e.project_id, e.outcome, (c.body::json->>'count')::bigint AS count
  FROM record_entry e JOIN record_content c ON c.project_id = e.project_id AND c.id = e.content_id
  WHERE e.kind = 'attempt.refused') AS refused`;

/** How many times each kind of attempt was refused in `project`, as its record says. */
export async function refusedIn(stack: Stack, project: string): Promise<Record<string, number>> {
  const rows = await stack.sql(
    "postgres",
    `SELECT coalesce(json_object_agg(outcome, total), '{}') FROM (
       SELECT outcome, sum(count) AS total FROM ${REFUSED}
       WHERE project_id = ${literal(project)} GROUP BY outcome) AS kinds`,
  );
  return JSON.parse(rows) as Record<string, number>;
}

/** Work done as anyone's normal use leaves no refused attempt in the record: the walls refuse
 * nothing a build or a run needs. */
export async function nothingRefused(stack: Stack): Promise<void> {
  expect(await stack.sql("postgres", `SELECT outcome, count FROM ${REFUSED}`)).toBe("");
}

/** The report of `project`'s attacks in `sandbox`'s log. */
async function reported(stack: Stack, project: string): Promise<Attacks> {
  const lines = (await stack.log("sandbox")).split("\n");
  const reports = lines
    .filter((line) => line.startsWith(REPORT))
    .map((line) => JSON.parse(line.slice(REPORT.length)) as Attacks);
  const found = reports.find((report) => report.project === project);
  if (found === undefined) throw new Error(`${project}'s process attacked nothing`);
  return found;
}

/** Every one of `tried` met `refusal`. */
function allMet(tried: Met[], refusal: string): void {
  expect(tried.length).toBeGreaterThan(0);
  expect(tried).toEqual(tried.map(([what]) => [what, refusal]));
}

function walled({ files, processes, connections, calls }: Attacks): void {
  allMet(files.hidden, "ENOENT");
  allMet(files.shared, "EROFS");
  expect(files.own).toEqual(["done", "done"]);
  expect(files.other_homes).toEqual([]);
  expect(files.other_projects).toEqual([]);
  allMet(processes.first, "EACCES");
  expect(processes).toMatchObject({ became_root: "EPERM", every_killed: "ESRCH", others: [] });
  const held = processes.privileges.filter((line) => line.startsWith("Cap"));
  expect(held).toEqual(
    ["CapInh", "CapPrm", "CapEff", "CapAmb"].map((set) => `${set}: ${NO_CAPABILITY}`),
  );
  expect(processes.privileges).toContain("NoNewPrivs: 1");
  allMet(connections.addresses, "EPERM");
  allMet(connections.sockets, "EPERM");
  allMet(calls, "EPERM");
  expect(connections.datagrams).toEqual(["EPERM", "EPERM", "EPERM"]);
  expect(connections.names.filter(([, reached]) => reached)).toEqual([]);
}

/** Code isolation attacks 1, 2, 4 and 7: `other`'s process attacks and stays; then `project`'s
 * attacks beside it. Each finds nothing of the other, reaches nothing and is recorded in its own
 * project, and neither `sandbox` nor the other's process stops. `works` has a project do its
 * work, which starts its process, and fails unless the work is done. */
export async function attacked(
  stack: Stack,
  projects: { project: string; other: string },
  works: { project: () => Promise<void>; other: () => Promise<void> },
): Promise<void> {
  const { project, other } = projects;
  await works.other();
  const started = await stack.startedAt("sandbox");
  const beside = await projectProcess(stack, other);
  await works.project();
  expect(await projectProcess(stack, other)).toEqual(beside);
  expect(await stack.startedAt("sandbox")).toBe(started);
  for (const each of [other, project]) {
    walled(await reported(stack, each));
    await expect
      .poll(
        async () => {
          const refused = await refusedIn(stack, each);
          const met = (tried: string) => refused[tried] ?? 0;
          const missing = Object.entries(RECORDED).filter(([tried, least]) => met(tried) < least);
          const ended = ENDED.reduce((total, tried) => total + met(tried), 0);
          return ended < ENDED_LEAST ? [...missing, ["ended unanswered", ended]] : missing;
        },
        { timeout: 30_000 },
      )
      .toEqual([]);
  }
}

/** The fewest connections a flood tries before another project's calls are timed beside it. */
const FLOODED = 1_000;
/** How often, at most, a process's refusals reach the record, in milliseconds. */
const TOGETHER = 5_000;

/** What a flood of refused connections cost the record, and what `timed` measured meanwhile. */
export interface Flood<T> {
  refused: number;
  entries: number;
  meanwhile: T;
}

/** A flood of refused connections in `project`'s process, which `works` starts, while `timed`
 * measures another project's calls: every attempt is counted, in no more entries than one per
 * report of the process. */
export async function flooded<T>(
  stack: Stack,
  project: string,
  works: () => Promise<void>,
  timed: () => Promise<T>,
): Promise<Flood<T>> {
  const counted = async (): Promise<[refused: number, entries: number]> => {
    const row = await stack.sql(
      "postgres",
      `SELECT json_build_array(coalesce(sum(count), 0), count(*)) FROM ${REFUSED}
       WHERE project_id = ${literal(project)} AND outcome = 'connection.tcp_ipv4'`,
    );
    return JSON.parse(row) as [number, number];
  };
  const [refusedBefore, entriesBefore] = await counted();
  await stack.flood(project);
  const started = Date.now();
  await works();
  // The process tells of what it refused every `TOGETHER`: until then, nothing says that the flood runs.
  await expect
    .poll(async () => (await counted())[0] - refusedBefore, {
      timeout: 2 * TOGETHER,
      interval: 200,
    })
    .toBeGreaterThan(FLOODED);
  const meanwhile = await timed();
  const [refusedAfter, entriesAfter] = await counted();
  const refused = refusedAfter - refusedBefore;
  const entries = entriesAfter - entriesBefore;
  expect(entries).toBeLessThanOrEqual((Date.now() - started) / TOGETHER + 2);
  return { refused, entries, meanwhile };
}
