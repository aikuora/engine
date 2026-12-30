// Screens the notes project's agent shows, end to end: a table and a component of the project's
// own reach its end user's session as one answer, whose text is the whole screen for any app, with the
// tree that draws it beside; one with code or a datum its component does not declare reaches the model with why, and the
// session with no part of it; and a session read again says the same. The operator's trace says a
// screen was shown or refused, and no log, trace or event holds what it said.
import { expect } from "vite-plus/test";

import { AGENT, choose, whole } from "./agents.ts";
import type { Agents } from "./agents.ts";
import { traceSession } from "./generated/operation.ts";
import type { Sent } from "./send.ts";
import { Talk, ended } from "./talk.ts";

/** What only the screens hold, shown and refused. */
export const SHOWN = `only on a screen ${process.pid}`;

/** Sends a message the model answers by showing `content`: its turn. */
async function show(run: Agents, talk: Talk, content: unknown[]): Promise<number> {
  await run.model.script(
    whole(run, choose("show", { title: "Your notes", content })),
    whole(run, { text: ["There ", "it is."] }),
  );
  const turn = await talk.send("show me my notes");
  await talk.until(ended);
  return turn;
}

/** Has the end user's model show a table and a note, then two screens that are refused. */
export async function aScreenIsShown(run: Agents, as: Sent): Promise<void> {
  const talk = await Talk.open(run.app, AGENT);
  const shown = await show(run, talk, [
    { kind: "collection", columns: ["text", "pinned"], rows: [[SHOWN, true]] },
    { kind: "component", name: "note", data: { text: SHOWN } },
  ]);
  expect(talk.kinds(shown)).toEqual(["message", "answer", "answer", "turn_ended"]);
  const { text, tree } = talk.one(shown, "answer");
  if (tree === undefined || tree === null) throw new Error("the answer has no tree");
  expect(text.split(SHOWN)).toHaveLength(3);
  expect(talk.pieces.some((piece) => piece.text.includes(SHOWN))).toBe(false);
  expect(tree.version).toBe(1);
  expect(tree.message).toMatchObject({
    version: "1.0",
    createSurface: {
      surfaceId: tree.id,
      components: [
        { id: "root", component: "group", title: "Your notes", children: ["n1", "n5"] },
        { component: "collection", columns: ["text", "pinned"], children: ["n2"] },
        { component: "record", children: ["n3", "n4"] },
        { component: "value", label: "text", value: SHOWN },
        { component: "value", label: "pinned", value: true },
        { component: "note", data: { text: SHOWN } },
      ],
    },
  });

  for (const part of [
    { kind: "text", text: SHOWN, onClick: "alert(1)" },
    { kind: "component", name: "note", data: { text: "a", owner: SHOWN } },
  ]) {
    const refused = await show(run, talk, [part]);
    expect(talk.kinds(refused)).toEqual(["message", "tree_refused", "answer", "turn_ended"]);
    const { error } = talk.one(refused, "tree_refused");
    expect(error.code).toBe("tree_refused");
    expect(JSON.stringify(error)).not.toContain(SHOWN);
  }
  await hidden(run, talk, as);
}

/** What the operator's trace, the logs and the record's feed say of the screens of `talk`. */
async function hidden(run: Agents, talk: Talk, as: Sent): Promise<void> {
  const trace = await traceSession(run.api.project, talk.id, as);
  if (trace.status !== 200) throw new Error(`traceSession answered ${trace.status}`);
  const steps = trace.data.turns.flatMap((turn) => turn.steps);
  const states = steps.filter((step) => step.tool === "show").map((step) => step.state);
  expect(states).toEqual(["succeeded", "failed", "failed"]);
  expect(JSON.stringify(trace.data)).not.toContain(SHOWN);
  for (const [name, log] of await run.stack.logs()) {
    expect(log.includes(SHOWN), `the log of ${name} holds a screen`).toBe(false);
  }
  const fed = `SELECT count(*) FROM event WHERE body::text LIKE '%${SHOWN}%'`;
  expect(await run.stack.sql("postgres", fed)).toBe("0");
}
