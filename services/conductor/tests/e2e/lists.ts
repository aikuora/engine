// Many writes a person approves with one answer, end to end: a script asks for them together, its end
// user reads them all in one list and takes one out, and each of the others reaches the notes API once.
// The engine stops while the list waits, and `egress`, `conductor` and `sandbox` one after another while
// its writes leave: the first two as a new version stops them, and `sandbox` as a crash would.
import { expect } from "vite-plus/test";

import { AGENT, choose, whole } from "./agents.ts";
import type { Agents } from "./agents.ts";
import { approveNode, notesIn } from "./calls.ts";
import type { InterfaceTree, TreeNode } from "./generated/platform.ts";
import { Talk, ended, isA } from "./talk.ts";

/** How many writes the script asks for, and the place of the one the end user takes out. */
const WRITES = 12;
const TAKEN_OUT = 5;
/** What names each write among the notes of the flow. */
const NOTE = `one of many ${process.pid}, "quoted" and \\ `;

/** The end user's list of `WRITES` writes, approved without one, leaves the others once each, whatever
 * the engine's stops: no list is approved without saying what it takes out. */
export async function aListSurvivesRestarts(run: Agents): Promise<void> {
  const notes = Array.from({ length: WRITES }, (_, at) => `${NOTE}${at + 1}`);
  const script = [
    `inputs = [{"text": text} for text in ${JSON.stringify(notes)}]`,
    `[each.state for each in together(add_note, inputs)]`,
  ].join("\n");
  await run.model.script(
    whole(run, choose("run_script", { script })),
    whole(run, { text: ["Added ", "them."] }),
  );
  const talk = await Talk.open(run.app, AGENT);
  const turn = await talk.send("add all of my notes");
  await talk.until((item) => isA(item, "tool_waiting"));
  const { approval_id, tree } = talk.one(turn, "tool_waiting");
  expect(shown(tree)).toEqual(notes);
  await atRest(run);
  await run.stack.stop("conductor");
  await run.stack.stop("sandbox");
  await run.stack.start("conductor");
  await run.stack.start("sandbox");
  await run.api.upAgain(talk.id);
  expect(await sent(run)).toEqual([]);
  const answer = (out?: string[]) =>
    run.api.answer(approval_id, tree.version, approveNode(tree) ?? "", out);
  const unansweredBefore = await unanswered(run);
  // What an app that shows no list sends.
  expect((await answer()).status).toBe(409);
  expect((await answer([`write-${TAKEN_OUT}`])).status).toBe(200);
  const left = notes.filter((_, at) => at + 1 !== TAKEN_OUT);
  let before = await moreLeft(run, 0, left.length);
  await run.stack.stop("egress");
  await run.stack.start("egress");
  before = await moreLeft(run, before, left.length);
  // The write `egress` was sending got its answer.
  await expect.poll(() => unanswered(run), { timeout: 30_000 }).toBe(unansweredBefore);
  await run.stack.stop("conductor");
  await run.stack.start("conductor");
  await run.api.upAgain(talk.id);
  await moreLeft(run, before, left.length);
  await run.stack.kill("sandbox");
  await run.stack.start("sandbox");
  await talk.until(ended);
  const states = statesOf(talk.one(turn, "script_ended"));
  // The write under way when the engine was killed may have been sent with no answer known.
  const unknown = states.flatMap((state, at) => (state === "uncertain" ? [at] : []));
  expect(unknown.length).toBeLessThanOrEqual(1);
  expect(states).toEqual(
    notes.map((_, at) => {
      if (at + 1 === TAKEN_OUT) return "taken_out";
      return unknown.includes(at) ? "uncertain" : "done";
    }),
  );
  const maybe = new Set(unknown.map((at) => notes[at]));
  const reached = await sent(run);
  expect(reached.filter((note) => !maybe.has(note))).toEqual(
    left.filter((note) => !maybe.has(note)),
  );
  expect(new Set(reached).size).toBe(reached.length);
  expect(talk.kinds(turn).filter((kind) => kind === "tool_waiting")).toHaveLength(1);
}

/** The text of each write `tree` shows, in order; it is a list that says how many it holds. */
function shown(tree: InterfaceTree): unknown[] {
  const { root } = tree;
  if (root.kind !== "list") throw new Error(`the tree is ${root.kind}, no list`);
  expect(root).toMatchObject({ number: 1, of: 1, count: WRITES, total_count: WRITES });
  const facts = (node: TreeNode) =>
    node.kind === "effect"
      ? node.children.flatMap((fact) => ("value" in fact ? fact.value : []))
      : [];
  return root.children.flatMap(facts);
}

/** The state of each write, as the script returned them. */
function statesOf(ended: { output?: unknown }): string[] {
  const { output } = ended;
  const value: unknown =
    typeof output === "object" && output !== null ? Reflect.get(output, "value") : undefined;
  if (!Array.isArray(value)) throw new Error(`the script returned ${JSON.stringify(output)}`);
  return value.map(String);
}

/** How many calls of the project left, or may have, with no answer yet: one that lost its answer stays
 * among them. */
async function unanswered(run: Agents): Promise<string> {
  const held = `SELECT count(*) FROM step WHERE project_id = '${run.api.project}' AND state IN ('sent', 'uncertain')`;
  return run.stack.sql("postgres", held);
}

/** How many writes the notes API received, once they are more than `before`, or all `most`. */
async function moreLeft(run: Agents, before: number, most: number): Promise<number> {
  const count = async () => (await sent(run)).length;
  await expect.poll(count, { timeout: 60_000 }).toBeGreaterThanOrEqual(Math.min(before + 1, most));
  return count();
}

/** The writes of the list the notes API received, in the order they came. */
async function sent(run: Agents): Promise<string[]> {
  const kept = await notesIn(run.notes, run.notesKey);
  return kept.map((note) => note.text).filter((text) => text.startsWith(NOTE));
}

/** Once no run of the project is under way: the list's writes and their script wait. */
async function atRest(run: Agents): Promise<void> {
  const held = `SELECT count(*) FROM run WHERE project_id = '${run.api.project}'
    AND state IN ('queued', 'running')`;
  await expect.poll(() => run.stack.sql("postgres", held), { timeout: 30_000 }).toBe("0");
}
