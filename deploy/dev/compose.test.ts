// `compose.yaml` here runs the engine from images alone, so what it needs of the repository's files
// is copied into it, and what the root compose.yaml protects is written again: these tests fail
// when a copy drifts from its file or a protection is lost. Docker's CLI only reads the files, so
// no Docker engine is needed.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { after, test } from "node:test";

interface Mounted {
  source: string;
  target?: string;
}

interface Service {
  image?: string;
  build?: unknown;
  user?: string;
  init?: boolean;
  privileged?: boolean;
  network_mode?: string;
  networks?: Record<string, unknown>;
  secrets?: Mounted[];
  configs?: Mounted[];
  volumes?: (Mounted & { type: string; read_only?: boolean })[];
  ports?: { host_ip?: string; published?: string; target: number }[];
  cap_add?: string[];
  cap_drop?: string[];
  security_opt?: string[];
  environment?: Record<string, string | null>;
  healthcheck?: { interval?: string; start_interval?: string; start_period?: string };
}

interface Composed {
  services: Record<string, Service>;
  networks: Record<string, { internal?: boolean }>;
  configs?: Record<string, { content?: string; file?: string }>;
  secrets: Record<string, { file: string }>;
}

const ROOT = resolve(import.meta.dirname, "../..");
const IMAGES = ["CONDUCTOR", "VAULT", "EGRESS", "SANDBOX", "MODEL", "ISSUER", "KEYS", "STANDIN"];
/** Where the engine's own images are named in these tests, by the variable that names each. */
const REGISTRY = "registry.example/engine-";
/** The file each inline config copies. */
const COPIES: Record<string, string> = {
  "conductor-roles.sql": "services/conductor/database/roles.sql",
  "vault-roles.sql": "services/vault/database/roles.sql",
  "pg_hba.conf": "deploy/local/postgres/pg_hba.conf",
  "openbao.hcl": "deploy/local/openbao/openbao.hcl",
  "openbao-init.sh": "deploy/local/openbao/init.sh",
};

const empty = mkdtempSync(join(tmpdir(), "aikuora-dev-compose-"));
after(() => {
  rmSync(empty, { recursive: true });
});

const settings = {
  AIKUORA_SECRETS_DIR: join(empty, "secrets"),
  AIKUORA_KEYS_USER: "501:20",
  AIKUORA_PLATFORM_PORT: "41001",
  AIKUORA_ISSUER_PORT: "41002",
  ...Object.fromEntries(
    IMAGES.map((name) => [`AIKUORA_IMAGE_${name}`, REGISTRY + name.toLowerCase()]),
  ),
};

/** The Compose files over one another as Compose reads them, from a folder that holds nothing else. */
function composed(files: string | string[], more: Record<string, string> = {}): Composed {
  const { PATH = "", HOME = "" } = process.env;
  const read = [files].flat().flatMap((file) => ["-f", join(ROOT, file)]);
  const args = ["compose", "-p", "test", ...read, "--profile", "*"];
  const text = execFileSync("docker", [...args, "config", "--format", "json"], {
    cwd: empty,
    env: { PATH, HOME, ...settings, ...more },
    encoding: "utf8",
  });
  return JSON.parse(text) as Composed;
}

const dev = composed("deploy/dev/compose.yaml");
const root = composed("compose.yaml");
const local = composed(["compose.yaml", "deploy/local/compose.yaml"]);

function service(of: Composed, name: string): Service {
  const found = of.services[name];
  assert.ok(found, name);
  return found;
}

/** What each mount gives, as `source:target`, in one order. */
function mounts(mounted: Mounted[] = []): string[] {
  return mounted.map(({ source, target }) => `${source}:${target ?? ""}`).toSorted();
}

test("each inline copy is the repository's file, whole", () => {
  assert.deepEqual(Object.keys(dev.configs ?? {}).toSorted(), Object.keys(COPIES).toSorted());
  for (const [name, path] of Object.entries(COPIES)) {
    // Compose prints a `$` as it reads one, doubled.
    const content = dev.configs?.[name]?.content?.replaceAll("$$", () => "$");
    assert.equal(content, readFileSync(join(ROOT, path), "utf8"), path);
  }
});

test("each copy is mounted where the root compose.yaml mounts its file", () => {
  for (const [name, { volumes = [] }] of Object.entries(root.services)) {
    const files = volumes.filter(({ type }) => type === "bind");
    const expected = files.map(({ source, target }) => {
      const copy = Object.keys(COPIES).find((key) => join(ROOT, COPIES[key] ?? "") === source);
      return { source: copy ?? source, target };
    });
    assert.deepEqual(mounts(service(dev, name).configs), mounts(expected), name);
  }
});

test("each health check asks often only while its service starts", () => {
  for (const composed of [root, dev, local]) {
    for (const [name, { healthcheck: asked }] of Object.entries(composed.services)) {
      if (asked === undefined) continue;
      const { interval, start_interval: starting, start_period: starts } = asked;
      assert.deepEqual([interval, starting, starts], ["30s", "250ms", "1m0s"], name);
    }
  }
});

test("nothing is built, and only the key maker mounts a folder of this machine", () => {
  for (const [name, { build, volumes = [] }] of Object.entries(dev.services)) {
    assert.equal(build, undefined, name);
    const folders = volumes.filter(({ type }) => type === "bind").map(({ source }) => source);
    assert.deepEqual(folders, name === "keys" ? [settings.AIKUORA_SECRETS_DIR] : [], name);
  }
});

test("each image is the engine's, by its variable, or another's by tag and digest", () => {
  const used = new Set<string>();
  for (const [name, { image = "" }] of Object.entries(dev.services)) {
    if (image.startsWith(REGISTRY)) {
      used.add(image.slice(REGISTRY.length).toUpperCase());
      continue;
    }
    assert.match(image, /^[^@]+:[^@:]+@sha256:[0-9a-f]{64}$/, name);
    assert.equal(image.split("@")[0], service(root, name).image, name);
  }
  assert.deepEqual([...used].toSorted(), IMAGES.toSorted());
});

test("only sandbox is given a capability or runs without AppArmor's profile, and exactly those its walls need", () => {
  const walls = ["CHOWN", "DAC_OVERRIDE", "FOWNER", "SETGID", "SETUID", "SYS_ADMIN", "SYS_CHROOT"];
  for (const composed of [root, dev]) {
    for (const [name, given] of Object.entries(composed.services)) {
      assert.notEqual(given.privileged, true, name);
      const added = (given.cap_add ?? []).toSorted();
      const loosened = (given.security_opt ?? []).filter((option) => option.includes("unconfined"));
      assert.deepEqual(added, name === "sandbox" ? walls : [], name);
      assert.deepEqual(loosened, name === "sandbox" ? ["apparmor=unconfined"] : [], name);
    }
    const { cap_drop: dropped, security_opt: options } = service(composed, "sandbox");
    assert.deepEqual(dropped, ["ALL"]);
    assert.ok(options?.includes("no-new-privileges:true"));
  }
});

test("each service keeps the root compose.yaml's secrets, privileges and networks", () => {
  for (const [name, protectedBy] of Object.entries(root.services)) {
    const ours = service(dev, name);
    assert.deepEqual(mounts(ours.secrets), mounts(protectedBy.secrets), name);
    for (const key of [
      "user",
      "init",
      "privileged",
      "cap_add",
      "cap_drop",
      "security_opt",
    ] as const) {
      assert.deepEqual(ours[key], protectedBy[key], `${name}'s ${key}`);
    }
    const networks = Object.keys(protectedBy.networks ?? {});
    // PostgreSQL's port is not published here, so the network that publishes it is gone.
    const kept = networks.filter((network) => network !== "database-port");
    assert.deepEqual(Object.keys(ours.networks ?? {}).toSorted(), kept.toSorted(), name);
  }
  for (const [name, { internal }] of Object.entries(dev.networks)) {
    assert.equal(internal, root.networks[name]?.internal, name);
  }
});

test("each unit reads the root compose.yaml's settings, and only local ones besides", () => {
  // Those that name what a local installation signs in at and sends to.
  const local = /_(PUBLIC_URL|LOCAL_ISSUERS|TEAM_ISSUER|GOVERNANCE_CLIENTS|PROVIDERS)$/;
  for (const [name, { environment = {} }] of Object.entries(root.services)) {
    const of = (all: Service["environment"] = {}) =>
      Object.fromEntries(Object.entries(all).filter(([setting]) => !local.test(setting)));
    assert.deepEqual(of(service(dev, name).environment), of(environment), name);
  }
});

test("only the platform, the issuer and the control ports are published, on this machine", () => {
  const published = Object.entries(dev.services).flatMap(([name, { ports = [] }]) =>
    ports.map((port) => {
      assert.equal(port.host_ip, "127.0.0.1", name);
      return `${name}:${port.target}=${port.published ?? ""}`;
    }),
  );
  assert.deepEqual(published.toSorted(), [
    "conductor:8080=41001",
    "issuer:8080=41002",
    "issuer:8081=",
    "model:8081=",
    "standin:8081=",
  ]);
});

test("the connectors, model providers and governance clients reach their units as given", () => {
  const given = {
    AIKUORA_EGRESS_CONNECTORS: '{"crm": "http://standin:8080/crm"}',
    AIKUORA_EGRESS_MODEL_PROVIDERS: '{"anthropic": "https://api.anthropic.com"}',
    AIKUORA_CONDUCTOR_GOVERNANCE_CLIENTS:
      '[{"id": "cli", "redirect_uris": ["http://127.0.0.1/c"]}]',
  };
  const { services } = composed("deploy/dev/compose.yaml", given);
  const reached = { ...services["conductor"]?.environment, ...services["egress"]?.environment };
  for (const [name, value] of Object.entries(given)) {
    assert.equal(reached[name], value, name);
  }
});
