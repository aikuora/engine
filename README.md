# Aikuora Engine

Aikuora Engine is the open, headless engine inside Aikuora: its platform, governance, deploy and
operation APIs, its event feed and its guarantees, with no page. The tools that use those APIs, the
`aikuora` CLI, the SDKs and the templates, live in [`Kit`](https://github.com/aikuora/kit). This
repository holds the engine's units under the [Apache-2.0 license](LICENSE), with the devtools,
checks, git hooks and workflows that judge every change, for the people and agents who build it.

## How to run it

Install proto, the C toolchain with git (on a Mac, `xcode-select --install`; on Linux, also the
headers of libseccomp, `libseccomp-dev` in Debian and Ubuntu), and Docker: the docker
CLI with a running Docker Engine, 25 or later, and the Compose plugin, from any provider (Docker Desktop, OrbStack,
Colima). The repository installs everything else, Rust included, and its tasks use the current
Docker context. Every command runs from the repository's root and works as written in a clean clone.

Install every pinned tool, the Node devtools and the git hooks:

```sh
proto install && moon run repo:setup
```

Run every check, changed or not:

```sh
moon run repo:check
```

Start the governed chain on this machine (the four units, PostgreSQL, OpenBao as `vault`'s key
service, Dex as the test OIDC provider, the test issuer as the team issuer, the end-to-end test's
notes API and the test model provider, isolated per worktree), print its host ports, and remove it:

```sh
moon run local:up
moon run local:ports
moon run local:down
```

`moon run local:up` prints, as `label: value` lines, the platform's address, Dex's issuer, the
platform's client id and secret at Dex, the test app's client id and secret at Dex, whose password
grant gives a test an end user's ID token without a browser, and Dex's two test users with their
passwords:
`admin@aikuora.example`, who redeems a project's invitation and so becomes its project admin, and
`visitor@aikuora.example`, who is never a project admin, so the engine refuses to sign them in, and the
notes API key a project admin enters through a governance client, which the notes API accepts and
`vault`'s configuration never holds; a model provider's key to enter so too, which the test model
provider accepts, as it accepts any; and
the team issuer's address, its control port's and the engine's client id there, `aikuora`. The first time, it also prints the operator credential. These values are made once per Compose project, one per worktree, and
kept in `target/local/<Compose project>/`, never committed; the platform's, Dex's and the test
issuer's host ports are kept there too, since Dex's configuration and the team
issuer's setting name them, and every other host port is left to Docker. So are the installation's
keys, which `tools/keys` makes: the units' service keys, the key of platform tokens and, in
`keys/`, the authority, each server's certificate and key, made for its name alone, `conductor`'s
request keys and the engine's own key; the units
reach each other, PostgreSQL and OpenBao only over TLS 1.3, each trusting only that authority, and
each is only on the Compose networks of the peers it reaches, which are internal, and only `egress`
is on the network of the test external systems. Docker publishes no port from an internal network,
so the platform listener's and PostgreSQL's ports each have a network of their own. Those two are
not internal, so they also give conductor and PostgreSQL a route out that neither uses. PostgreSQL
takes a network connection only over TLS, so a client on this machine reaches its published port with `sslmode=require` at least; `docker exec` with
`psql` reaches it through its local socket. The images' cargo target cache is named after the
worktree, so a worktree's build never reuses what another compiled. `moon run local:down` removes
them with the stack, so the next start makes new ones.

Follow the engine's event feed, every project's action record as it commits, with the operator
credential `moon run local:up` printed the first time; `curl` resumes after an event with
`-H "Last-Event-ID: <position>"`:

```sh
curl -N -H "Authorization: Bearer <operator credential>" <platform>/v1/events/stream
```

An operator creates a project through the operation API with the operator credential, trusting
Dex with the platform's client id there and its client secret sealed for `vault`. The invitation
its answer holds is a token: a governance client the installer registered
(`AIKUORA_CONDUCTOR_GOVERNANCE_CLIENTS`) passes it to the governance API's `authorize`, and the project
admin signs in at Dex as `admin@aikuora.example`, which redeems it; after that, the client signs them
in again without it. The engine is headless: it serves no page, and a project admin governs only
through the governance API. The local run registers a governance client only when it is started
with one, as in
`AIKUORA_CONDUCTOR_GOVERNANCE_CLIENTS='[{"id":"cli","redirect_uris":["http://127.0.0.1/callback"]}]' moon run local:up`,
whose loopback address matches any port.

A deploy's build keeps the component it compiled with its version, in `conductor`'s PostgreSQL,
and each run loads the component of the version that was newest when its tool call was asked for,
so a project's tools run once the deploy API says its version runs. `sandbox` keeps that component
compiled too, so the first run of a version loads it.

Every model call of the local run reaches the test model provider, `egress` sending both kinds,
`anthropic` and `openai`, to it over plain HTTP on the Compose network; with nothing scripted, it
answers the last message by fixed rules over the agent's tools: `/<tool> {json}` or a message that
names a tool asks for it, `add a note <text>` asks for `add_note` and `list my notes` for
`list_notes`, and anything else is answered with what it can call. `moon run local:ports` prints its
control port as `model`, where a test scripts its answers ([`tools/model`](tools/model/README.md)).
To talk to a real provider instead, start the run with the override set to nothing, so `egress`
reaches each kind's official address over TLS, and enter the provider's real key through a
governance client:

```sh
AIKUORA_EGRESS_MODEL_PROVIDERS= moon run local:up
```

The local run's engine has a team issuer, the test issuer
([`tools/issuer`](tools/issuer/README.md)), so a project made with `team: true` is governed by the
builder's team: it gets no invitation, and its admins sign in there, with no password, as the
person a sign-in's `login_hint` names, once a test has set them, with the projects they govern, on
the control port `moon run local:ports` prints as `team-issuer-control`.

[`deploy/dev/compose.yaml`](deploy/dev/compose.yaml) runs the engine for a builder's own project
from images alone: it builds nothing and reads no file of this repository, so it runs from any
folder, and its first lines say what to set. It has the test issuer, the test model provider and a
stand-in for external systems, no Dex and no notes API, and publishes no PostgreSQL port. The files
it needs are copied into it, so a change to PostgreSQL's roles or access rules, or to OpenBao's
configuration or preparation, is made in both, which `moon run dev:test` checks.

Format the Rust and TypeScript code:

```sh
moon run repo:format
```

| Other task | Command |
|---|---|
| Run the checks a change affects, as the CI does | `moon ci` |
| Run the unit tests, the contract tests and the checks' fixture tests | `moon run repo:test` |
| Check that the local run's cleanup removes only the images this repository built | `moon run local:test` |
| Check that the Compose file for published images matches the repository's files and keeps the protections of `compose.yaml` | `moon run dev:test` |
| Measure how long `aikuora dev` takes to open a project and to use a tool, on a machine doing nothing else | `node deploy/dev/times.ts <aikuora>` |
| Check the scripts that build and publish a release, with no Docker | `moon run release:test` |
| Write every generated contract from its unit's code | `moon run repo:contracts` |
| Check the migrations' catalog, in containers | `moon run repo:catalog` |
| Run the units' tests against their migrations in PostgreSQL, and against OpenBao, in containers | `moon run repo:integration` |
| Run the end-to-end test of the engine's flows through its APIs with its fixtures, deployed, governed, used and followed, in Docker, with no browser | `moon run repo:e2e` |
| Run the pull-request workflow in containers, as GitHub would for a pull request to `main` | `act pull_request` |

proto ignores the plugins of `.prototools` in a folder it does not trust, so the first `proto
install` installs only proto's built-in tools; `moon run repo:setup` trusts the repository with
`proto trust` and installs the rest.

## Units

| Unit | Folder | What it does |
|---|---|---|
| [conductor](services/conductor/README.md) | `services/conductor` | Runs each agent's sessions and turns, asking its model through `egress` and its tools through Grants and approvals; governs tool calls, each call of a run a step that a write's approval by the person the run acts for lets out, shown in an interface tree whose action node and version they answer with, or ends rejected or expired, hands out runs, replayed from their start once approved, and records every call, model calls included, before it leaves, with its answer, and meters model tokens, executions and each run attempt's compute for the person who asked, answering a project's usage to its operator; makes projects and passes each OIDC client secret to `vault` sealed; trades an app's end user's ID token for a platform token every end user's call carries, and signs them out; serves no page: signs project admins in through `egress` for a governance client's governance token, and lets a project admin approve a version's changes, enter each connector's credential and each declared model provider's key, sealed, add or remove an app, and revoke a Grant, a credential or a key |
| [contracts](contracts/README.md) | `contracts` | The schemas of what crosses between units |
| [vault](services/vault/README.md) | `services/vault` | Keeps each project's credentials sealed for its own key, and gives `egress` the one a call, a code exchange or a model call needs |
| [egress](services/egress/README.md) | `services/egress` | Sends a run's call to its external system, built only from the call as `conductor` recorded it, and an agent's model call to its provider, each once `conductor` recorded it, and has `conductor` keep each one's outcome, and reaches a project's OIDC providers for `conductor`, each only at its configured base URL |
| [sandbox](services/sandbox/README.md) | `services/sandbox` | Runs tools as WebAssembly components, each run from the one its version's build kept, a project's runs at once, each in its own instance and its only way out its calls, an attempt ending where a call waits for its approval; builds each version's component and keeps it compiled |
| [link](crates/link/README.md) | `crates/link` | Shared library: HTTP to one configured base URL, and nowhere else, to another unit over TLS 1.3 trusting only the installation's authority; and the TLS 1.3 listener the server units serve with |
| [protocol](crates/protocol/README.md) | `crates/protocol` | Shared library: the internal contracts' wire types |
| [config](crates/config/README.md) | `crates/config` | Shared library: a unit's settings from the environment, checked at start |

`tools/checks` holds the repository's own checks, `tools/schema` holds the contract tests'
shared checks, with jsonschema, [`tools/model`](tools/model/README.md) is the test model
provider the tests script and the local run answers every model call with, never deployed
elsewhere, and [`tools/keys`](tools/keys/README.md) makes an installation's keys, its authority and a
certificate for each server's name, once per installation.
[`tools/standin`](tools/standin/README.md) is the stand-in for a connector's external system, which
keeps what it is sent in memory and answers it back, never deployed either, and
[`tools/listening`](tools/listening/README.md) is the health check the images carry in place of a
shell.

## Documentation

| Document | What it answers |
|---|---|
| [docs/checks.md](docs/checks.md) | What does each check reject, when does the CI run it, and how do the hooks run them? |
| [docs/conductor/](docs/conductor) | How does each module of `conductor` work? One page for each, listed in [its `README.md`](services/conductor/README.md) |
| [docs/releases.md](docs/releases.md) | How is the engine released, what does a release publish, and how is it rehearsed and verified? |
| [CONTRIBUTING.md](CONTRIBUTING.md) | How do I propose a change? |
