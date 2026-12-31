// An approved write whose system answers late, end to end: the notes API keeps it at once and answers
// 10 seconds later, and meanwhile each program that takes part in sending it is told to stop, which gives
// it less than that. The write is never sent again, and its call never ends as if it had not left.
import { setTimeout as pause } from "node:timers/promises";

import { expect } from "vite-plus/test";

import type { Agents } from "./agents.ts";
import { notesWith, text } from "./calls.ts";
import { literal } from "./flow.ts";
import type { Talk } from "./talk.ts";

/** Long enough for the notes API to have answered a slow note. */
const ANSWERED_MS = 11_000;
/** What a call says that was sent, when nobody knows what became of it. */
const UNKNOWN = /was sent before and whose answer is not known/;

interface Stopped {
  program: string;
  /** Whether it is still away when the answer comes. */
  away: boolean;
  /** Whether the answer is known in the end. */
  known: boolean;
}

/** `egress` asks and `sandbox` waits for the answer, so it is lost with either. `conductor` only keeps
 * it: back in time, it is given the answer. */
const STOPS: Stopped[] = [
  { program: "egress", away: false, known: false },
  { program: "sandbox", away: false, known: false },
  { program: "conductor", away: false, known: true },
  { program: "conductor", away: true, known: false },
];

/** Each of `STOPS` stops while an approved write of the end user has left and has no answer yet. */
export async function aSlowWriteIsNeverSentAgain(run: Agents, talk: Talk): Promise<void> {
  for (const [at, { program, away, known }] of STOPS.entries()) {
    const note = `slow ${at + 1}, ${program} stops ${process.pid}`;
    const received = async () => (await notesWith(run.notes, run.notesKey, note)).length;
    const id = text((await run.api.addNote(note)).body, "id");
    const approval = await run.api.waiting(id);
    if (approval === undefined) throw new Error("the write never waited");
    expect((await run.api.approve(approval)).status).toBe(200);
    await expect.poll(received, { timeout: 30_000, interval: 50 }).toBe(1);
    expect(await stepsOf(run, id)).toBe("sent");
    await run.stack.stop(program);
    if (away) await pause(ANSWERED_MS);
    await run.stack.start(program);
    await run.api.upAgain(talk.id);
    const ended = await run.api.finished(id);
    if (known) expect(ended.state).toBe("succeeded");
    else expect(ended).toMatchObject({ state: "failed", body: expect.stringMatching(UNKNOWN) });
    expect(await received()).toBe(1);
  }
}

/** How each write of the tool call `id` stands. */
function stepsOf(run: Agents, id: string): Promise<string> {
  const held = `SELECT string_agg(state, ',') FROM step
    WHERE project_id = ${literal(run.api.project)} AND run_id = ${literal(id)}`;
  return run.stack.sql("postgres", held);
}
