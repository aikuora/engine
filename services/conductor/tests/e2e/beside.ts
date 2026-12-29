// What another project's scripts at their limits do to a project's calls, measured on demand with
// AIKUORA_E2E_MEASURE=1 beside `latency.ts`, which measures the calls alone: the other project's
// scripts loop, fill memory, print without end and call too many tools, more at once than its
// process runs, so its own queue is full too. Each is stopped with its reason and sent again.
import { expect } from "vite-plus/test";

import { AGENT } from "./agents.ts";
import type { TestApp } from "./app.ts";
import type { Fixture } from "./bundle.ts";
import * as notes from "./fixtures/notes.ts";
import type { TestModel } from "./model.ts";
import type { Client } from "./sessions.ts";
import { client } from "./sessions.ts";
import { Talk, ended, isA } from "./talk.ts";

/** The model of the other project's agent, whose answers are scripted apart. */
export const GREEDY_MODEL = "claude-haiku-5-5";
/** How many of its scripts a project's process runs at once, and how many are asked for, over it. */
const RUN_AT_ONCE = 8;
const AT_ONCE = 12;
/** How long three rounds may take: each ends once its last scripts reach their 60 seconds. */
export const ROUNDS_MS = 15 * 60_000;
/** Each goes past a limit of its own. */
const GREEDY = [
  "while True:\n    pass",
  "held = []\nwhile True:\n    held.append(bytearray(8 * 1024 * 1024))",
  "while True:\n    print('y' * 1024)",
  "for each in range(300):\n    list_notes()",
];

/** The notes fixture on a model of its own. */
export const greedy: Fixture = {
  ...notes,
  manifest: {
    ...notes.manifest,
    models: (notes.manifest.models ?? []).map((model) => ({ ...model, id: GREEDY_MODEL })),
  },
};

/** The sessions of `app`'s end user in `project`. */
export function sessionsOf(platform: string, project: string, app: TestApp): Client {
  return client({ platform, project, token: app.token, reconnectMs: 200 });
}

/** What `act` answers while `app`'s project runs as many scripts as it may, and how many began. */
export async function beside<T>(
  app: Client,
  model: TestModel,
  act: () => Promise<T>,
): Promise<{ scripts: number; answer: T }> {
  let on = true;
  let scripts = 0;
  let next = 0;
  const one = async (): Promise<void> => {
    while (on) {
      const text = GREEDY[next % GREEDY.length];
      next += 1;
      const talk = await Talk.open(app, AGENT);
      await model.script({ choices: [{ tool: "run_script", input: { script: text } }] });
      const turn = await talk.send("go past your limits");
      await talk.until((item) => isA(item, "script"));
      scripts += 1;
      await talk.until((item) => ended(item));
      expect(talk.one(turn, "script_ended")).toMatchObject({
        state: "failed",
        error: { code: "script_failed" },
      });
    }
  };
  const all = Promise.all(Array.from({ length: AT_ONCE }, one));
  try {
    await expect.poll(() => scripts, { timeout: 60_000 }).toBeGreaterThanOrEqual(RUN_AT_ONCE);
    const answer = await act();
    return { scripts, answer };
  } finally {
    on = false;
    await all;
  }
}
