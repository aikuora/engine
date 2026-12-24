// The release's scripts, on small image layouts made here in place of the images Docker builds,
// with skopeo and cosign faked: what a release publishes is complete, says what it is, and is
// signed only as what its files name; and a rehearsal is given no way to publish.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  cpSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { after, test } from "node:test";
import { assemble, type Published } from "./assemble.ts";
import { IMAGES, labels, LOCAL_USE_LABEL } from "./images.ts";
import type { Descriptor } from "./layout.ts";

const ROOT = resolve(import.meta.dirname, "../..");
const VERSION = "0.1.0";
const REVISION = "5222867";
const LOCAL = ["issuer", "keys", "model", "standin"];
const NAMES: Record<string, string> = {
  conductor: "ghcr.io/aikuora/engine-conductor",
  vault: "ghcr.io/aikuora/engine-vault",
  egress: "ghcr.io/aikuora/engine-egress",
  sandbox: "ghcr.io/aikuora/engine-sandbox",
  model: "ghcr.io/aikuora/engine-dev-model",
  issuer: "ghcr.io/aikuora/engine-dev-issuer",
  keys: "ghcr.io/aikuora/engine-dev-keys",
  standin: "ghcr.io/aikuora/engine-dev-standin",
};
const WORKFLOW = "aikuora/engine/.github/workflows/release.yml@refs/tags/engine-v0.1.0";

const scratch = mkdtempSync(join(tmpdir(), "aikuora-release-test-"));
after(() => {
  rmSync(scratch, { recursive: true });
});

function read<T>(...path: string[]): T {
  return JSON.parse(readFileSync(join(...path), "utf8")) as T;
}

/** Writes `value` as a blob of the layout in `folder`, as Docker's builder does. */
function blob(folder: string, value: unknown): { digest: string; size: number } {
  const bytes = JSON.stringify(value);
  const hash = createHash("sha256").update(bytes).digest("hex");
  mkdirSync(join(folder, "blobs/sha256"), { recursive: true });
  // Docker's builder leaves each blob read-only.
  writeFileSync(join(folder, "blobs/sha256", hash), bytes, { mode: 0o444 });
  return { digest: `sha256:${hash}`, size: bytes.length };
}

/** The layout of one image for one processor, with the base layer every image shares. */
function build(folder: string, architecture: string, marks: Record<string, string>): void {
  const config = blob(folder, { os: "linux", architecture, config: { Labels: marks } });
  const mediaType = "application/vnd.oci.image.manifest.v1+json";
  const layers = [blob(folder, "the base every image shares")];
  const manifest = blob(folder, { schemaVersion: 2, mediaType, config, layers });
  const manifests = [{ mediaType, ...manifest }];
  writeFileSync(join(folder, "index.json"), JSON.stringify({ schemaVersion: 2, manifests }));
}

/** The layouts of every image for both processors, in a folder of their own. */
function builds(name: string): string {
  const folder = join(scratch, name);
  for (const image of IMAGES) {
    for (const architecture of ["amd64", "arm64"]) {
      build(join(folder, architecture, image.name), architecture, labels(image, VERSION, REVISION));
    }
  }
  return folder;
}

const release = join(scratch, "release");
assemble(VERSION, REVISION, builds("builds"), release);
const published = read<Published>(release, "files/images.json");

test("the images are those the Compose file of one machine names", () => {
  const compose = readFileSync(join(ROOT, "deploy/dev/compose.yaml"), "utf8");
  const named = [...compose.matchAll(/\$\{AIKUORA_IMAGE_([A-Z]+)/g)].map(([, name = ""]) =>
    name.toLowerCase(),
  );
  assert.deepEqual(Object.keys(published.images).toSorted(), [...new Set(named)].toSorted());
});

test("images.json names each image by the digest its index has, for both processors", () => {
  assert.equal(published.version, VERSION);
  const { manifests } = read<{ manifests: Descriptor[] }>(release, "images/index.json");
  assert.equal(manifests.length, IMAGES.length);
  for (const { digest, annotations } of manifests) {
    const name = annotations?.["org.opencontainers.image.ref.name"] ?? "";
    assert.equal(published.images[name]?.image, NAMES[name]);
    assert.equal(published.images[name]?.digest, digest);
    const hash = digest.replace("sha256:", "");
    const bytes = readFileSync(join(release, "images/blobs/sha256", hash));
    assert.equal(createHash("sha256").update(bytes).digest("hex"), hash);
    const index = JSON.parse(bytes.toString()) as { manifests: Descriptor[] };
    const platforms = index.manifests.map(
      ({ platform }) => `${platform?.os}/${platform?.architecture}`,
    );
    assert.deepEqual(platforms, ["linux/amd64", "linux/arm64"]);
    assert.deepEqual(published.images[name]?.platforms, platforms);
  }
});

test("the four images for local use only say so on themselves, in images.json, in the notes and by name", () => {
  const marked = IMAGES.filter((image) => labels(image, "", "")[LOCAL_USE_LABEL] === "true");
  assert.deepEqual(marked.map(({ name }) => name).toSorted(), LOCAL);
  for (const image of IMAGES) {
    const title = labels(image, "", "")["org.opencontainers.image.title"];
    assert.equal(`ghcr.io/aikuora/${title}`, NAMES[image.name]);
  }
  const listed = Object.entries(published.images).filter(([, { localUseOnly }]) => localUseOnly);
  assert.deepEqual(listed.map(([name]) => name).toSorted(), LOCAL);
  const [before = "", local = ""] = readFileSync(join(release, "notes.md"), "utf8").split(
    "### For local use only",
  );
  for (const [name, { digest }] of Object.entries(published.images)) {
    const row = `| \`${NAMES[name]}\` | \`${digest}\` |`;
    assert.equal(local.includes(row), LOCAL.includes(name), name);
    assert.equal(before.includes(row), !LOCAL.includes(name), name);
  }
});

test("the files are the public contracts, the Compose file and images.json", () => {
  const contracts = readdirSync(join(ROOT, "contracts/external"));
  assert.deepEqual(
    readdirSync(join(release, "files")).toSorted(),
    [...contracts, "compose.yaml", "images.json"].toSorted(),
  );
  assert.equal(
    readFileSync(join(release, "files/compose.yaml"), "utf8"),
    readFileSync(join(ROOT, "deploy/dev/compose.yaml"), "utf8"),
  );
});

test("an image of another processor, version or commit, or a missing one, stops the release", () => {
  const image = IMAGES.find(({ name }) => name === "model");
  assert.ok(image);
  const marks = labels(image, VERSION, REVISION);
  const unmarked = Object.fromEntries(
    Object.entries(marks).filter(([label]) => label !== LOCAL_USE_LABEL),
  );
  const wrong: [string, string, Record<string, string>, RegExp][] = [
    ["processor", "amd64", marks, /not linux\/arm64/],
    ["version", "arm64", labels(image, "0.0.9", REVISION), /image\.version/],
    ["commit", "arm64", labels(image, VERSION, "5a28c87"), /image\.revision/],
    ["mark", "arm64", unmarked, /local-use-only/],
  ];
  for (const [name, architecture, marks, expected] of wrong) {
    const folder = builds(name);
    rmSync(join(folder, "arm64/model"), { recursive: true });
    const to = join(scratch, `${name}-release`);
    assert.throws(() => assemble(VERSION, REVISION, folder, to), /ENOENT/, name);
    build(join(folder, "arm64/model"), architecture, marks);
    assert.throws(() => assemble(VERSION, REVISION, folder, to), expected, name);
  }
});

/** Runs publish.ts on `from`, and gives how it ended and each command it ran, in order. */
function publish(from: string, workflow = WORKFLOW): { status: number | null; calls: string[] } {
  const bin = join(from, "bin");
  mkdirSync(bin);
  const calls = join(from, "calls");
  writeFileSync(calls, "");
  // `skopeo inspect` answers with the index the layout holds for the image asked for.
  const fake = `#!${process.execPath}
const { appendFileSync, readFileSync } = require("node:fs");
const { basename } = require("node:path");
const args = process.argv.slice(2);
const command = basename(process.argv[1]);
appendFileSync(${JSON.stringify(calls)}, [command, ...args].join(" ") + "\\n");
if (command === "skopeo" && args[0] === "inspect") {
  const layout = ${JSON.stringify(join(from, "images"))};
  const name = args.at(-1).match(/engine-(?:dev-)?([a-z]+):/)[1];
  const { manifests } = JSON.parse(readFileSync(layout + "/index.json", "utf8"));
  const { digest } = manifests.find((it) => Object.values(it.annotations).includes(name));
  process.stdout.write(readFileSync(layout + "/blobs/sha256/" + digest.slice(7)));
}
`;
  for (const command of ["skopeo", "cosign"]) {
    writeFileSync(join(bin, command), fake);
    chmodSync(join(bin, command), 0o755);
  }
  const { status } = spawnSync(process.execPath, [join(import.meta.dirname, "publish.ts"), from], {
    env: { PATH: bin, GITHUB_WORKFLOW_REF: workflow },
  });
  return { status, calls: readFileSync(calls, "utf8").trim().split("\n") };
}

test("each image is pushed by its version, then signed and verified by its digest", () => {
  const from = join(scratch, "published");
  cpSync(release, from, { recursive: true });
  const { status, calls } = publish(from);
  assert.equal(status, 0);
  const expected = Object.entries(published.images).flatMap(([name, { image, digest }]) => [
    `skopeo copy --all --preserve-digests oci:${join(from, "images")}:${name} docker://${image}:${VERSION}`,
    `skopeo inspect --raw docker://${image}:${VERSION}`,
    `cosign sign --yes ${image}@${digest}`,
    `cosign verify ${image}@${digest} --certificate-identity https://github.com/${WORKFLOW} --certificate-oidc-issuer https://token.actions.githubusercontent.com`,
  ]);
  assert.deepEqual(calls, expected);
});

test("an image the registry serves with another digest is never signed", () => {
  const from = join(scratch, "tampered");
  cpSync(release, from, { recursive: true });
  const other = structuredClone(published);
  Object.assign(other.images["conductor"] ?? {}, { digest: `sha256:${"0".repeat(64)}` });
  writeFileSync(join(from, "files/images.json"), JSON.stringify(other));
  const { status, calls } = publish(from);
  assert.notEqual(status, 0);
  assert.deepEqual(
    calls.filter((call) => call.startsWith("cosign")),
    [],
  );
});

test("a rehearsal has no permission, sign-in or secret to publish with", () => {
  for (const name of ["release-rehearsal", "release-candidate"]) {
    const text = readFileSync(join(ROOT, `.github/workflows/${name}.yml`), "utf8");
    const code = text.replaceAll(/^\s*#.*$/gm, "");
    const permissions = [...code.matchAll(/^( *)permissions:(.*)\n((?:\1 +.*\n)*)/gm)];
    assert.deepEqual(
      permissions.map(([, indent, inline = "", block = ""]) => [
        indent,
        inline.trim(),
        block.trim(),
      ]),
      [["", "", "contents: read"]],
      name,
    );
    assert.doesNotMatch(code, /secrets|github\.token|publish\.ts|login|--push|environment:/, name);
  }
});

test("every job of a release waits for the repository's variable", () => {
  const text = readFileSync(join(ROOT, ".github/workflows/release.yml"), "utf8");
  const jobs = text
    .slice(text.indexOf("\njobs:\n"))
    .split(/^ {2}(?=[a-z]+:$)/m)
    .slice(1);
  assert.equal(jobs.length, 3);
  for (const job of jobs) {
    assert.match(job, /^ {4}if: vars\.RELEASES == 'on'$/m);
  }
});

test("the release writes its version in the name egress sends", () => {
  const config = read<{ packages: Record<string, { "extra-files": string[] }> }>(
    ROOT,
    "release-please-config.json",
  );
  const marked = config.packages["."]?.["extra-files"].map((path) =>
    readFileSync(join(ROOT, path), "utf8").match(
      /"aikuora-engine\/\d+\.\d+\.\d+".*x-release-please-version/g,
    ),
  );
  assert.equal(marked?.length, 1);
  assert.equal(marked[0]?.length, 1);
});

test("build.ts refuses a name that is no image of the engine, before it builds", () => {
  const script = join(import.meta.dirname, "build.ts");
  assert.throws(
    () =>
      execFileSync(process.execPath, [script, VERSION, REVISION, scratch, "ingress"], {
        stdio: "pipe",
      }),
    /not an image of the engine: ingress/,
  );
});
