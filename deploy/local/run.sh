#!/bin/sh
# The governed chain on this machine, in Docker: the platform's compose.yaml with the end-to-end
# tests' overlay, which adds the notes API, and the local run's, which adds Dex as the test OIDC
# provider, the test issuer as the team issuer and the test model provider, under a Compose project
# named after this worktree.
#
#   run.sh up       builds and starts everything, and prints the platform's address, how to sign
#                   in at Dex (its issuer, the platform's client id and secret, its two test users
#                   with their passwords, and the notes API key a project admin enters through a
#                   governance client), a model provider's key to enter so too, the team issuer's
#                   address, its control port's and the engine's client id there, and, the first
#                   time, the operator's credential; the labels that name `console` mean any
#                   governance client
#   run.sh ports    prints `platform=<port>`, `dex=<port>`, `notes=<port>`, `postgres=<port>`,
#                   `model=<port>`, the test model provider's control port, `team-issuer=<port>`
#                   and `team-issuer-control=<port>`, the test issuer's
#   run.sh down     stops and removes everything, volumes included
#   run.sh prune    removes this repository's images that no container uses, built over a week
#                   ago, which `up` also does once a week
#
# The project is `engine-<cksum of the worktree's path>`, or AIKUORA_LOCAL_PROJECT when set. Each project
# keeps its own files in target/local/<project>/, removed with it: the service keys, the key
# conductor signs platform tokens with, the installation's authority with each server's certificate
# and key, conductor's request keys and the engine's own key in `keys/`, the notes API key a project admin enters
# through a governance client, Dex's configuration with the client secrets and the test users'
# passwords, and the three host ports a browser needs fixed, since Dex's configuration and the
# team issuer's setting name them: the platform listener's, Dex's and the test issuer's.
# Those three are free loopback ports the operating system gives once per project, checked at every
# start; Docker picks every other host port, so two worktrees never share a project or a port. The
# images' cargo target cache is named after the worktree, whatever the project, so a worktree's
# end-to-end stacks reuse what it compiled, and another worktree's never do.
#
# Dex has two test users: admin@aikuora.example, who redeems a project's invitation and so becomes its
# project admin, and visitor@aikuora.example, who is never a project admin, so signing in as them is
# refused. A project trusts this Dex once an operator creates it through the operation API with
# Dex's issuer, the platform's client id there and its client secret sealed for `vault`; the
# invitation its answer holds is the token a governance client signs the project admin in with.
# conductor registers a governance client only when the run starts
# with one, as in
#   AIKUORA_CONDUCTOR_GOVERNANCE_CLIENTS='[{"id":"cli","redirect_uris":["http://127.0.0.1/callback"]}]' moon run local:up
# whose loopback address matches any port. The engine serves no page. A project's runs load the component
# its deploy's build kept. AIKUORA_MODEL_CALL_TIME, when set, is how long egress reads a model's
# answer, as the engine's end-to-end test shortens it. Every model call reaches the test model provider, which accepts any key;
# with AIKUORA_EGRESS_MODEL_PROVIDERS set to nothing, each kind's official address instead, with the
# real key a project admin entered.
#
# Dex's password grant is on here only, so a test gets an end user's ID token without a browser:
# the test app, `test-app`, which a test's project adds, asks for one for either test user with its
# client secret at Dex.
#
# The test issuer signs in, with no password, whomever its control port names, with the projects
# their role claim names: a project made with `team: true` is governed by them, and its admins sign
# in there with the engine's client id, `aikuora`, and no secret.
set -eu
cd "$(dirname "$0")/../.."
root=$(pwd)
worktree=engine-$(printf '%s' "$root" | cksum | cut -d' ' -f1)
project=${AIKUORA_LOCAL_PROJECT:-$worktree}
state=target/local
e2e=services/conductor/tests/e2e

secrets=$state/$project
dex=$secrets/dex
client_id=aikuora-console
test_app=test-app
team_client=aikuora
admin=admin@aikuora.example
visitor=visitor@aikuora.example

# Compose over the three files with this project's kept values; a profile its caller names, as
# `keys` does, reaches it too.
compose() {
  AIKUORA_SECRETS_DIR="$root/$secrets" \
    AIKUORA_NOTES_ENTERED_KEY=$(cat "$secrets/notes-entered-key" 2>/dev/null || true) \
    AIKUORA_PLATFORM_PORT=$(cat "$secrets/platform-port" 2>/dev/null || true) \
    AIKUORA_DEX_PORT=$(cat "$secrets/dex-port" 2>/dev/null || true) \
    AIKUORA_ISSUER_PORT=$(cat "$secrets/team-issuer-port" 2>/dev/null || true) \
    COMPOSE_PROFILES=${COMPOSE_PROFILES-} \
    AIKUORA_CARGO_TARGET="engine-cargo-target-$worktree" \
    docker compose -p "$project" -f compose.yaml -f "$e2e/compose.yaml" -f deploy/local/compose.yaml "$@"
}

# A random secret in `file`, made once, readable only by this machine's user.
secret() {
  if [ ! -s "$1" ]; then
    (umask 077 && od -An -N"$2" -tx1 /dev/urandom | tr -d ' \n' >"$1")
  fi
}

# The service keys, one per pair of a calling and a called unit, made once per Compose project:
# conductor's and egress's to vault (`conductor-key`, `egress-key`), egress's to conductor's
# record (`record-key`), conductor's to egress's outbound requests (`outbound-key`), and sandbox's
# to conductor's work API (`sandbox-key`), the root of every project's own key. The containers'
# users read them through Compose's secrets, which are bind mounts, so they are readable by all on
# this machine, in a folder only this project uses.
service_keys() {
  mkdir -p "$secrets"
  for pair in conductor egress record outbound sandbox; do
    secret "$secrets/$pair-key" 32
    chmod 0644 "$secrets/$pair-key"
  done
}

# The key conductor signs platform tokens with, made once per Compose project, read as the service
# keys are: 32 random bytes are a whole Ed25519 private key (RFC 8032), written in PKCS#8's fixed
# form (RFC 8410), its 16-byte prefix in octal, then in base64 on one line.
token_keys() {
  mkdir -p "$secrets"
  if [ ! -s "$secrets/token-keys" ]; then
    (umask 077 && {
      printf '\060\056\002\001\000\060\005\006\003\053\145\160\004\042\004\040'
      dd if=/dev/urandom bs=32 count=1 2>/dev/null
    } | base64 >"$secrets/token-keys")
  fi
  chmod 0644 "$secrets/token-keys"
}

# The installation's authority, each server's certificate and key, conductor's request keys and
# the engine's own key, made once per Compose project by `tools/keys`, in an image the Dockerfile
# builds as it builds the test model provider, run as this machine's user so the files are this
# user's. The authority's private key is never written, so once they are made it signs nothing
# else; removing the folder makes a new set at the next start, and a set made before the engine
# had its own key gets that key alone. The containers' users read them through Compose's secrets,
# as they read the service keys.
keys() {
  mkdir -p "$secrets/keys"
  if [ ! -s "$secrets/keys/ca.pem" ] || [ ! -s "$secrets/keys/engine-key" ]; then
    AIKUORA_KEYS_USER="$(id -u):$(id -g)" COMPOSE_PROFILES=keys compose run --rm --build --no-deps keys
  fi
}

# The notes API's key, made once per Compose project: only the notes API receives it, never vault's
# configuration, so a call carries it only once a project admin entered it through a governance
# client.
entered_key() {
  mkdir -p "$secrets"
  secret "$secrets/notes-entered-key" 24
}

# A key for a model provider, made once per Compose project, for a project admin to enter through
# a governance client: the test model provider accepts any, so it stands for one only this run
# uses.
model_key() {
  mkdir -p "$secrets"
  secret "$secrets/model-key" 24
}

# A loopback port the operating system gives as free now.
free_port() {
  node -e "const s = require('node:net').createServer();
    s.listen(0, '127.0.0.1', () => { process.stdout.write(String(s.address().port)); s.close(); });"
}

# Whether nothing answers at 127.0.0.1:<port> and this machine's user may listen there.
is_free() {
  node -e "const net = require('node:net'); const port = Number(process.argv[1]);
    const probe = net.connect(port, '127.0.0.1');
    probe.on('connect', () => { probe.destroy(); process.exit(1); });
    probe.on('error', () => {
      const server = net.createServer().on('error', () => process.exit(1));
      server.listen(port, '127.0.0.1', () => server.close(() => process.exit(0)));
    });" "$1"
}

# The host port kept for `name`, the one a browser reaches `service`'s `target` port at: given by
# the operating system the first time; then, at every start, it must be free or already held by
# this Compose project, or the start fails naming it and never picks another.
keep_port() {
  name=$1 service=$2 target=$3
  file=$secrets/$name-port
  if [ ! -s "$file" ]; then
    picked=$(free_port)
    while grep -qx "$picked" "$secrets"/*-port 2>/dev/null; do
      picked=$(free_port)
    done
    printf '%s\n' "$picked" >"$file"
    return
  fi
  kept=$(cat "$file")
  held=$(compose port "$service" "$target" 2>/dev/null || true)
  if [ "${held##*:}" != "$kept" ] && ! is_free "$kept"; then
    echo "port $kept, kept in $secrets for $name, is in use: free it, or run \`moon run local:down\`, which removes this project and its kept ports, so the next start picks new ones" >&2
    exit 1
  fi
}

# Dex's configuration, written once per Compose project beside its kept ports: the issuer on Dex's
# port, the platform's client with a secret of its own and its callback on the platform's port,
# the test app's client with a secret of its own, the password grant for it, and the two test users
# with a password each. Dex knows a password only by its bcrypt hash, which Dex's own image makes
# with the gomplate it carries, so this machine needs no hashing tool.
dex_config() {
  if [ -s "$dex/config.yaml" ]; then
    return
  fi
  mkdir -p "$dex"
  secret "$secrets/dex-client-secret" 32
  secret "$secrets/test-app-secret" 32
  secret "$secrets/admin-password" 12
  secret "$secrets/visitor-password" 12
  hashes=$(
    AIKUORA_ADMIN_PASSWORD=$(cat "$secrets/admin-password")
    AIKUORA_VISITOR_PASSWORD=$(cat "$secrets/visitor-password")
    export AIKUORA_ADMIN_PASSWORD AIKUORA_VISITOR_PASSWORD
    compose run --rm --no-deps -T -e AIKUORA_ADMIN_PASSWORD -e AIKUORA_VISITOR_PASSWORD \
      --entrypoint gomplate dex \
      -i '{{ crypto.Bcrypt (getenv "AIKUORA_ADMIN_PASSWORD") }} {{ crypto.Bcrypt (getenv "AIKUORA_VISITOR_PASSWORD") }}'
  )
  # Dex runs as its own user and reads the file through a bind mount, as vault reads the keys.
  cat >"$dex/config.yaml" <<CONFIG
# Dex, the local run's test OIDC provider, for the Compose project $project; written by
# deploy/local/run.sh. Its signing keys and sign-ins live in memory, so a restart forgets them.
issuer: $(issuer)
storage:
  type: memory
web:
  http: 0.0.0.0:5556
oauth2:
  responseTypes: [code]
  skipApprovalScreen: true
  # The password grant, with the test users' passwords, so a test signs an end user in with no
  # browser; never on outside the local run.
  passwordConnector: local
enablePasswordDB: true
staticClients:
  - id: $client_id
    name: Aikuora Engine
    secret: $(cat "$secrets/dex-client-secret")
    redirectURIs:
      - $(platform)/v1/sign-in/callback
  - id: $test_app
    name: Test app
    secret: $(cat "$secrets/test-app-secret")
staticPasswords:
  - email: $admin
    username: admin
    userID: 6f1d4c3e-2a8b-4f6e-9c1d-3b5a7e9f0a21
    hash: "${hashes% *}"
  - email: $visitor
    username: visitor
    userID: 9a2e5b7c-4d1f-4e3a-8b6c-1f0d2e4a6c83
    hash: "${hashes#* }"
CONFIG
  chmod 0644 "$dex/config.yaml"
}

# The platform's address as a browser reaches it, Dex's issuer and the test issuer's issuer.
platform() {
  printf 'http://localhost:%s' "$(cat "$secrets/platform-port")"
}
issuer() {
  printf 'http://localhost:%s/dex' "$(cat "$secrets/dex-port")"
}
team_issuer() {
  printf 'http://localhost:%s' "$(cat "$secrets/team-issuer-port")"
}

# How to sign in, as `label: value` lines.
sign_in() {
  printf 'platform: %s\n' "$(platform)"
  printf 'issuer: %s\n' "$(issuer)"
  printf 'client id: %s\n' "$client_id"
  printf 'client secret: %s\n' "$(cat "$secrets/dex-client-secret")"
  printf 'test app client id: %s\n' "$test_app"
  printf 'test app client secret at Dex: %s\n' "$(cat "$secrets/test-app-secret")"
  printf 'project admin, who redeems the invitation: %s\n' "$admin"
  printf 'project admin password: %s\n' "$(cat "$secrets/admin-password")"
  printf 'never a project admin: %s\n' "$visitor"
  printf 'never a project admin password: %s\n' "$(cat "$secrets/visitor-password")"
  printf 'notes API key, to enter in console: %s\n' "$(cat "$secrets/notes-entered-key")"
  printf 'model provider key, to enter in console: %s\n' "$(cat "$secrets/model-key")"
  printf 'team-issuer: %s\n' "$(team_issuer)"
  printf 'team-issuer control: http://127.0.0.1:%s\n' "$(port issuer 8081)"
  printf 'team client id: %s\n' "$team_client"
}

# Removes the images this repository's Compose files built, by the label each carries, that no
# container uses and that were built over a week ago, so repeated builds do not fill the disk. It
# touches nothing else on the machine: no other project's containers, images, networks or volumes,
# and no build cache, which Docker collects on its own.
prune() {
  docker image prune --all --force --filter label=engine.local --filter until=168h >/dev/null
}

# Runs `prune` once a week, noted in target/.
weekly_prune() {
  mark="$state/last-prune"
  if [ ! -f "$mark" ] || [ -n "$(find "$mark" -mtime +7)" ]; then
    prune
    mkdir -p "$state"
    touch "$mark"
  fi
}

# The host port Docker picked for a service's port; fails when the service is not running.
port() {
  address=$(compose port "$1" "$2" 2>/dev/null || true)
  if [ -z "$address" ]; then
    echo "$1 is not running: run \`moon run local:up\` first" >&2
    exit 1
  fi
  echo "${address##*:}"
}

case "${1:-}" in
  up)
    service_keys
    token_keys
    keys
    entered_key
    model_key
    keep_port platform conductor 8080
    keep_port dex dex 5556
    keep_port team-issuer issuer 8080
    dex_config
    weekly_prune
    compose up --build --detach --wait --wait-timeout 600
    # The operator's credential, printed by the install only at first start.
    compose logs --no-log-prefix conductor-install
    # The migrations, the install and OpenBao's preparation have done their work; their stopped
    # containers would only make the project look half up.
    compose rm --force conductor-migrate conductor-install vault-migrate openbao-init >/dev/null
    sign_in
    ;;
  ports)
    # Each assigned apart, so a service that is not running stops the script.
    platform_port=$(port conductor 8080)
    dex_port=$(port dex 5556)
    notes_port=$(port notes 8080)
    postgres_port=$(port postgres 5432)
    model_port=$(port model 8081)
    team_issuer_port=$(port issuer 8080)
    team_issuer_control_port=$(port issuer 8081)
    printf 'platform=%s\ndex=%s\nnotes=%s\npostgres=%s\nmodel=%s\n' \
      "$platform_port" "$dex_port" "$notes_port" "$postgres_port" "$model_port"
    printf 'team-issuer=%s\nteam-issuer-control=%s\n' "$team_issuer_port" "$team_issuer_control_port"
    ;;
  down)
    compose down --volumes --remove-orphans
    rm -rf "$secrets"
    ;;
  prune)
    prune
    ;;
  *)
    echo "usage: run.sh up|ports|down|prune" >&2
    exit 2
    ;;
esac
