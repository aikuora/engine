// Joins the images `build.ts` built for each processor and writes everything a release publishes,
// with no network and no credential:
//
//   node deploy/release/assemble.ts <version> <revision> <builds> <release>
//
// `<release>/images` is one OCI image layout with every image under its name, `<release>/files`
// holds the files attached to the GitHub Release, and `<release>/notes.md` the text added to its
// notes. It fails when an image lacks a processor or a label.
import { constants, copyFileSync, mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { ARCHITECTURES, IMAGES, type Image, labels, packageName, REGISTRY } from "./images.ts";
import { type Built, Layout, readBuilt } from "./layout.ts";
import { notes } from "./notes.ts";

const ROOT = resolve(import.meta.dirname, "../..");
const CONTRACTS = join(ROOT, "contracts/external");

/** `images.json`, the file of a release that names each image by its digest. */
export interface Published {
  version: string;
  images: Record<
    string,
    { image: string; digest: string; platforms: string[]; localUseOnly: boolean }
  >;
}

/** The image for one processor, once it says it is what this release builds. */
function checked(folder: string, architecture: string, expected: Record<string, string>): Built {
  const built = readBuilt(folder);
  const { os, architecture: actual } = built.descriptor.platform ?? {};
  if (os !== "linux" || actual !== architecture) {
    throw new Error(`${folder} is for ${os}/${actual}, not linux/${architecture}`);
  }
  for (const [name, value] of Object.entries(expected)) {
    if (built.labels[name] !== value) {
      throw new Error(`${folder} has the label ${name} "${built.labels[name]}", not "${value}"`);
    }
  }
  return built;
}

function attach(folder: string, published: Published): void {
  mkdirSync(folder, { recursive: true });
  const contracts = readdirSync(CONTRACTS).map((name) => join(CONTRACTS, name));
  for (const file of [join(ROOT, "deploy/dev/compose.yaml"), ...contracts]) {
    // The files of a release share one folder, so one that hides another is an error.
    copyFileSync(file, join(folder, basename(file)), constants.COPYFILE_EXCL);
  }
  const json = `${JSON.stringify(published, null, 2)}\n`;
  writeFileSync(join(folder, "images.json"), json, { flag: "wx" });
}

export function assemble(version: string, revision: string, builds: string, release: string): void {
  const architectures = Object.values(ARCHITECTURES).toSorted();
  const layout = new Layout(join(release, "images"));
  const publish = (image: Image) => {
    const marks = labels(image, version, revision);
    const built = architectures.map((architecture) =>
      checked(join(builds, architecture, image.name), architecture, marks),
    );
    return {
      image: REGISTRY + packageName(image),
      digest: layout.add(image.name, built, marks),
      platforms: architectures.map((architecture) => `linux/${architecture}`),
      localUseOnly: image.localUseOnly,
    };
  };
  const images = Object.fromEntries(IMAGES.map((image) => [image.name, publish(image)]));
  layout.close();
  const published = { version, images };
  attach(join(release, "files"), published);
  writeFileSync(join(release, "notes.md"), notes(published));
}

if (import.meta.main) {
  const [version, revision, builds, release] = process.argv.slice(2);
  if (!version || !revision || !builds || !release) {
    throw new Error("usage: assemble.ts <version> <revision> <builds> <release>");
  }
  assemble(version, revision, builds, release);
}
