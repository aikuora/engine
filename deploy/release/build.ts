// Builds the images of a release for this machine's processor, each into a folder of its own as an
// OCI image layout, `<folder>/<architecture>/<name>`. It pushes nothing and signs in nowhere.
//
//   node deploy/release/build.ts <version> <revision> <folder> [<name>...]
//
// It builds every image unless some are named. Docker's current builder must be able to write an
// OCI layout, which the default one cannot when Docker keeps its images outside containerd.
import { execFileSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { ARCHITECTURES, IMAGES, type Image, labels } from "./images.ts";

const ROOT = resolve(import.meta.dirname, "../..");

const [version, revision, folder, ...names] = process.argv.slice(2);
if (!version || !revision || !folder) {
  throw new Error("usage: build.ts <version> <revision> <folder> [<name>...]");
}
const unknown = names.filter((name) => !IMAGES.some((image) => image.name === name));
if (unknown.length > 0) {
  throw new Error(`not an image of the engine: ${unknown.join(", ")}`);
}
const architecture = ARCHITECTURES[process.arch];
if (!architecture) {
  throw new Error(`no image is built for ${process.arch}`);
}

function build(image: Image, to: string): void {
  const marks = Object.entries(labels(image, version ?? "", revision ?? ""));
  mkdirSync(to, { recursive: true });
  const args = ["buildx", "build", "--target", image.name, "--platform", `linux/${architecture}`];
  args.push(...marks.flatMap(([name, value]) => ["--label", `${name}=${value}`]));
  // Without BuildKit's own attestations the layout holds one manifest, the image's.
  args.push("--provenance=false", "--sbom=false");
  args.push("--output", `type=oci,tar=false,dest=${to}`, ROOT);
  execFileSync("docker", args, { stdio: "inherit" });
}

for (const image of IMAGES) {
  if (names.length === 0 || names.includes(image.name)) {
    build(image, resolve(join(folder, architecture, image.name)));
  }
}
