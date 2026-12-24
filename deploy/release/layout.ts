// Reads and joins OCI image layouts, the folders an image is kept in with no registry: blobs named
// by their digest, and an `index.json` that names the images. Joining here rather than in a
// registry gives each image its digest before anything is published.
import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  writeFileSync,
} from "node:fs";
import { join } from "node:path";

const INDEX = "application/vnd.oci.image.index.v1+json";
const REFERENCE = "org.opencontainers.image.ref.name";
const BLOBS = "blobs/sha256";

export interface Descriptor {
  mediaType: string;
  digest: string;
  size: number;
  platform?: { os: string; architecture: string };
  annotations?: Record<string, string>;
}

interface Config {
  os: string;
  architecture: string;
  config?: { Labels?: Record<string, string> };
}

/** One processor's image, as its layout holds it. */
export interface Built {
  folder: string;
  descriptor: Descriptor;
  labels: Record<string, string>;
}

function digestOf(bytes: Uint8Array): string {
  return `sha256:${createHash("sha256").update(bytes).digest("hex")}`;
}

function readBlob(folder: string, digest: string): Buffer {
  const bytes = readFileSync(join(folder, BLOBS, digest.replace("sha256:", "")));
  if (digestOf(bytes) !== digest) {
    throw new Error(`${folder}: a blob is not what its digest ${digest} says`);
  }
  return bytes;
}

function parse<T>(bytes: Buffer): T {
  return JSON.parse(bytes.toString("utf8")) as T;
}

/** The one image of the layout in `folder`, with the processor and labels of its configuration. */
export function readBuilt(folder: string): Built {
  const { manifests } = parse<{ manifests: Descriptor[] }>(
    readFileSync(join(folder, "index.json")),
  );
  const [found, ...others] = manifests;
  if (!found || others.length > 0) {
    throw new Error(`${folder} holds ${manifests.length} images, not one`);
  }
  const manifest = parse<{ config: Descriptor }>(readBlob(folder, found.digest));
  const { os, architecture, config } = parse<Config>(readBlob(folder, manifest.config.digest));
  const { mediaType, digest, size } = found;
  return {
    folder,
    descriptor: { mediaType, digest, size, platform: { os, architecture } },
    labels: config?.Labels ?? {},
  };
}

/** A layout that holds each image under its name, an index of its processors' images. */
export class Layout {
  readonly #folder: string;
  readonly #images: Descriptor[] = [];

  constructor(folder: string) {
    this.#folder = folder;
    mkdirSync(join(folder, BLOBS), { recursive: true });
  }

  /** Adds `built` as the one image `name`, and gives its digest. */
  add(name: string, built: Built[], annotations: Record<string, string>): string {
    for (const { folder } of built) {
      for (const blob of readdirSync(join(folder, BLOBS))) {
        // Images share layers, and a blob's name is its content, so one copy serves them all.
        const kept = join(this.#folder, BLOBS, blob);
        if (!existsSync(kept)) {
          copyFileSync(join(folder, BLOBS, blob), kept);
        }
      }
    }
    const manifests = built.map(({ descriptor }) => descriptor);
    const bytes = Buffer.from(
      JSON.stringify({ schemaVersion: 2, mediaType: INDEX, manifests, annotations }),
    );
    const digest = digestOf(bytes);
    writeFileSync(join(this.#folder, BLOBS, digest.replace("sha256:", "")), bytes);
    this.#images.push({
      mediaType: INDEX,
      digest,
      size: bytes.length,
      annotations: { [REFERENCE]: name },
    });
    return digest;
  }

  /** Writes what makes the folder a layout, once every image is in it. */
  close(): void {
    writeFileSync(
      join(this.#folder, "index.json"),
      JSON.stringify({ schemaVersion: 2, mediaType: INDEX, manifests: this.#images }),
    );
    writeFileSync(
      join(this.#folder, "oci-layout"),
      JSON.stringify({ imageLayoutVersion: "1.0.0" }),
    );
  }
}
