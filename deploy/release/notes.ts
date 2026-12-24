// The text a release adds to its changelog: its images, which of them are for local use only, and
// how to verify one.
import type { Published } from "./assemble.ts";

const WORKFLOW = "https://github.com/aikuora/engine/.github/workflows/release.yml";

function table(images: Published["images"], localUseOnly: boolean): string {
  const rows = Object.values(images)
    .filter((image) => image.localUseOnly === localUseOnly)
    .map(({ image, digest }) => `| \`${image}\` | \`${digest}\` |`);
  return ["| Image | Digest |", "|---|---|", ...rows].join("\n");
}

export function notes({ version, images }: Published): string {
  return `
## Images

Each is for arm64 and x86-64, tagged \`${version}\` and signed by its digest.

${table(images, false)}

### For local use only

These four serve an engine that runs on one machine, and must never be deployed anywhere else: the
test model accepts any key, the test issuer signs anyone in with no password, the key maker writes
an installation's keys to a folder, and the stand-in keeps what it is sent in memory. \`dev\` in their
names says so too.

${table(images, true)}

## Verifying an image

With cosign 3, and each image by its digest:

\`\`\`sh
cosign verify <image>@<digest> \\
  --certificate-identity ${WORKFLOW}@refs/tags/engine-v${version} \\
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
\`\`\`

## Files

\`images.json\` names each image with its digest, for a script to read. \`compose.yaml\` runs the
engine on one machine from these images. The others are the engine's public contracts.
`;
}
