// The images a release publishes: one per target of the root Dockerfile, for the same processors.

export interface Image {
  /** The Dockerfile's target, and what the release's files and the Compose file call it. */
  name: string;
  description: string;
  /** Whether it is safe only on one machine: it accepts any key, signs anyone in or makes keys. */
  localUseOnly: boolean;
}

export const REGISTRY = "ghcr.io/aikuora/";

/** The image's package in the registry. A published name is permanent, and says if it is local. */
export function packageName({ name, localUseOnly }: Image): string {
  return localUseOnly ? `engine-dev-${name}` : `engine-${name}`;
}

/** The processors each image is for, as Docker names them, and Node's name for each. */
export const ARCHITECTURES: Record<string, string> = { arm64: "arm64", x64: "amd64" };

export const LOCAL_USE_LABEL = "com.aikuora.engine.local-use-only";

export const IMAGES: Image[] = [
  {
    name: "conductor",
    description: "Runs each agent's sessions and governs and records every tool call",
    localUseOnly: false,
  },
  {
    name: "vault",
    description: "Keeps each project's credentials sealed for its own key",
    localUseOnly: false,
  },
  {
    name: "egress",
    description: "Sends every call to an external system or a model provider, once recorded",
    localUseOnly: false,
  },
  {
    name: "sandbox",
    description: "Builds and runs a project's tools as WebAssembly components",
    localUseOnly: false,
  },
  {
    name: "model",
    description: "The test model provider, which accepts any key. For local use only",
    localUseOnly: true,
  },
  {
    name: "issuer",
    description: "The test issuer, which signs anyone in with no password. For local use only",
    localUseOnly: true,
  },
  {
    name: "keys",
    description: "Makes the keys of an engine that runs on one machine. For local use only",
    localUseOnly: true,
  },
  {
    name: "standin",
    description: "The stand-in for a connector's external system. For local use only",
    localUseOnly: true,
  },
];

/** What each image says of itself, on the image and on the index that joins its processors. */
export function labels(image: Image, version: string, revision: string): Record<string, string> {
  return {
    "org.opencontainers.image.title": packageName(image),
    "org.opencontainers.image.description": `${image.description}.`,
    "org.opencontainers.image.source": "https://github.com/aikuora/engine",
    "org.opencontainers.image.licenses": "Apache-2.0",
    "org.opencontainers.image.version": version,
    "org.opencontainers.image.revision": revision,
    ...(image.localUseOnly ? { [LOCAL_USE_LABEL]: "true" } : {}),
  };
}
