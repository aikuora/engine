// The project admin of a project `aikuora dev` runs, through the engine's governance API: the local
// issuer signs the developer in with no password, so a script can approve what its own test project
// waits for. The command itself takes that answer only from a person.
import { createHash, randomBytes } from "node:crypto";

import { Jar, teamIssuer } from "../../services/conductor/tests/e2e/providers.ts";

/** The governance client `aikuora dev` registers, and where it signs in: read and never reached. */
const CLIENT = "aikuora-cli";
const REDIRECT = "http://127.0.0.1:9/callback";
const DEVELOPER = "developer";

/** Where the project's engine answers, and the project's id. */
export interface At {
  readonly platform: string;
  readonly project: string;
}

interface Proof {
  readonly code: string;
  readonly code_verifier: string;
}

function path({ platform, project }: At, below: string): string {
  return `${platform}/v1/projects/${project}/${below}`;
}

/** Signs the developer in, for `act` when it is an act's: the one-time code and its verifier. */
async function signedIn(at: At, act?: string): Promise<Proof> {
  const verifier = randomBytes(32).toString("base64url");
  const query = new URLSearchParams({
    client_id: CLIENT,
    redirect_uri: REDIRECT,
    state: randomBytes(32).toString("base64url"),
    code_challenge: createHash("sha256").update(verifier).digest("base64url"),
    code_challenge_method: "S256",
    login_hint: DEVELOPER,
    ...(act === undefined ? {} : { act }),
  });
  const jar = new Jar();
  const back = await teamIssuer(jar, `${path(at, "authorize")}?${query}`, REDIRECT);
  const code = new URL(back).searchParams.get("code");
  if (code === null) throw new Error("the developer's sign-in was refused");
  return { code, code_verifier: verifier };
}

async function answered<T>(answer: Response): Promise<T> {
  if (!answer.ok) throw new Error(`${answer.url} answered ${answer.status}`);
  return (await answer.json()) as T;
}

/** Approves everything the project's newest version waits for. */
export async function approveAll(at: At): Promise<void> {
  const trade = { grant_type: "authorization_code", redirect_uri: REDIRECT, client_id: CLIENT };
  const form = new URLSearchParams({ ...trade, ...(await signedIn(at)) });
  const traded = await fetch(path(at, "governance/token"), { method: "POST", body: form });
  const { access_token: token } = await answered<{ access_token: string }>(traded);
  const authorization = `Bearer ${token}`;
  const headers = { authorization, "content-type": "application/json" };
  const post = (below: string, body: object) =>
    fetch(path(at, below), { method: "POST", headers, body: JSON.stringify(body) });
  const waiting = await answered<{ version_id: string; manifest_hash: string }>(
    await fetch(path(at, "changes"), { headers }),
  );
  const { version_id, manifest_hash } = waiting;
  const act = { kind: "approve_changes", version_id, manifest_hash };
  const { id } = await answered<{ id: string }>(await post("acts", act));
  await answered(await post(`acts/${id}/perform`, await signedIn(at, id)));
}
