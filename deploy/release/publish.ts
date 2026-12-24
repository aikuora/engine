// Pushes the images `assemble.ts` joined, tagged by version, and signs each by its digest:
//
//   node deploy/release/publish.ts <release>
//
// Only the release workflow runs it, on a release tag: the signature's identity is the workflow
// and the tag that GitHub gives the job, in GITHUB_WORKFLOW_REF. Pushing the same release again
// changes nothing, so a run that failed halfway can be run again.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { Published } from "./assemble.ts";

const [release] = process.argv.slice(2);
const workflow = process.env["GITHUB_WORKFLOW_REF"];
if (!release || !workflow) {
  throw new Error("usage: GITHUB_WORKFLOW_REF=<workflow>@<ref> publish.ts <release>");
}

function run(command: string, args: string[]): void {
  execFileSync(command, args, { stdio: "inherit" });
}

const { version, images } = JSON.parse(
  readFileSync(join(release, "files/images.json"), "utf8"),
) as Published;

for (const [name, { image, digest }] of Object.entries(images)) {
  const tagged = `docker://${image}:${version}`;
  const from = `oci:${join(release, "images")}:${name}`;
  run("skopeo", ["copy", "--all", "--preserve-digests", from, tagged]);
  // What the registry serves is what the release's file names, or nothing is signed.
  const served = execFileSync("skopeo", ["inspect", "--raw", tagged]);
  const actual = `sha256:${createHash("sha256").update(served).digest("hex")}`;
  if (actual !== digest) {
    throw new Error(`${image}:${version} is ${actual} in the registry, not ${digest}`);
  }
  const signed = `${image}@${digest}`;
  run("cosign", ["sign", "--yes", signed]);
  const identity = ["--certificate-identity", `https://github.com/${workflow}`];
  const issuer = ["--certificate-oidc-issuer", "https://token.actions.githubusercontent.com"];
  run("cosign", ["verify", signed, ...identity, ...issuer]);
}
