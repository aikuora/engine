// A script the notes project's model writes, end to end: it reads the notes and adds one, whose
// write waits for its end user's approval while `sandbox`, started again meanwhile, holds nothing of
// it; once approved it goes on with the note written once, and gives the model only what it returned.
// Then what each may see of it: the end user reads its text in their session; the operator's trace
// says which tools it called, with their state and times; and no log, trace or event holds its text.
import { expect } from "vite-plus/test";

import { AGENT, choose, whole } from "./agents.ts";
import type { Agents } from "./agents.ts";
import { approveNode, notesIn, notesWith } from "./calls.ts";
import { traceSession } from "./generated/operation.ts";
import type { Sent } from "./send.ts";
import { Talk, ended, isA } from "./talk.ts";

/** What only the script's text holds. */
export const MARK = `counted_by_a_script_${process.pid}`;

/** Has the end user's model write a script that adds `note` between two reads: the session, once
 * the script ended. `sandbox` stops while the write waits, and the end user answers `action`. */
export async function aScriptWaitsAndGoesOn(run: Agents, as: Sent): Promise<void> {
  const note = `added by a script ${process.pid}`;
  const before = (await notesIn(run.notes, run.notesKey)).length;
  const text = [
    `${MARK} = len(list_notes()["notes"])`,
    `add_note(text="${note}")`,
    `[${MARK}, len(list_notes()["notes"])]`,
  ].join("\n");
  await run.model.script(
    whole(run, choose("run_script", { script: text })),
    whole(run, { text: ["Counted ", "and added it."] }),
  );
  const talk = await Talk.open(run.app, AGENT);
  const turn = await talk.send("count my notes and add one");
  await talk.until((item) => isA(item, "tool_waiting"));
  // Both its write's attempt and its own end once they report the wait.
  const held = `SELECT count(*) FROM run WHERE project_id = '${run.api.project}'
    AND state IN ('queued', 'running')`;
  await expect.poll(() => run.stack.sql("postgres", held), { timeout: 30_000 }).toBe("0");
  await run.stack.stop("sandbox");
  await run.stack.start("sandbox");
  expect(await notesWith(run.notes, run.notesKey, note)).toEqual([]);
  const { approval_id, tree } = talk.one(turn, "tool_waiting");
  const answered = await run.api.answer(approval_id, tree.version, approveNode(tree) ?? "");
  expect(answered.status).toBe(200);
  await talk.until(ended);
  expect(talk.kinds(turn)).toEqual([
    "message",
    "script",
    "tool_waiting",
    "script_ended",
    "answer",
    "turn_ended",
  ]);
  expect(talk.one(turn, "script").text).toBe(text);
  expect(talk.one(turn, "script_ended")).toMatchObject({
    state: "succeeded",
    output: { value: [before, before + 1] },
  });
  expect(await notesWith(run.notes, run.notesKey, note)).toHaveLength(1);
  await seen(run, talk, as);
}

/** What the operator's trace, the logs and the record's feed say of the script of `talk`. */
async function seen(run: Agents, talk: Talk, as: Sent): Promise<void> {
  const trace = await traceSession(run.api.project, talk.id, as);
  if (trace.status !== 200) throw new Error(`traceSession answered ${trace.status}`);
  const step = trace.data.turns[0]?.steps.find((each) => each.tool === "run_script");
  const call = (tool: string) => ({
    tool,
    state: "succeeded",
    start: expect.any(String),
    duration_ms: expect.any(Number),
  });
  expect(step).toMatchObject({
    run_state: "succeeded",
    calls: [call("list_notes"), call("add_note"), call("list_notes")],
  });
  expect(JSON.stringify(trace.data)).not.toContain(MARK);
  for (const [name, log] of await run.stack.logs()) {
    expect(log.includes(MARK), `the log of ${name} holds the script`).toBe(false);
  }
  const fed = await run.stack.sql(
    "postgres",
    `SELECT count(*) FROM event WHERE body::text LIKE '%${MARK}%'`,
  );
  expect(fed).toBe("0");
}
