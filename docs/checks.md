# What does each check reject?

`moon run repo:check` runs every check below; `moon ci` runs those a change affects. Each fails on
what its row says.

| Check | What fails it |
|---|---|
| `format-check` | Rust code rustfmt would change |
| `ts-format-check` | TypeScript code, `.ts` and `.tsx`, Oxfmt would change |
| `ts-lint` | any Oxlint warning: a file over 400 lines, a function over 60 lines, nesting over 4, more than 5 parameters, a complexity over 10, or `any` |
| `typecheck` | a TypeScript type error in the engine's end-to-end test, with its clients and types generated from the contracts it uses; `dev:typecheck` and `release:typecheck` check the types of `deploy/dev`'s test and `deploy/release`'s scripts |
| `clippy` | any Clippy lint of `Cargo.toml` and `clippy.toml`: unsafe code, `unwrap`, a function over 60 lines, nesting over 4, more than 5 parameters, a lint silenced without a reason, a tracing macro outside the `telemetry` crate, a direct TCP connection, printing to the terminal |
| `deny` | a dependency with a license outside the list, from an unknown source, with an advisory, or a banned crate used outside its wrappers |
| `filesize` | a code file over 400 lines without its tests |
| `reasons` | a suppression of a check without its reason, or a lint silenced where it may not be: a tracing macro outside `telemetry`, a direct TCP connection outside `egress`, `link` and `vault-key-provider`, printing outside `checks`, and unsafe code anywhere but `services/sandbox/src/runs/adapters/kept.rs` |
| `lint-config` | lint configuration below the root, or a crate that does not inherit the workspace's lints |
| `complexity` | a function with a cyclomatic complexity over 10 (lizard) |
| `duplication` | a duplicated block over 50 tokens (jscpd) |
| `catalog` | a table of a unit's migrations without project or organization isolation, but the restricted tables (`operator_credential`, `seal`, `feed_floor`), readable by one role only, and the event feed's `event`, which must isolate its rows by `operator_id`; a record that can be changed (in a unit whose catalog names its record); or a function with its owner's rights other than the erasure function, the work functions, each returning only project ids, read by a role that sees only the columns its functions name, and the event feed's expiry, each called only by the application role |
| `layers` | in a module of a unit, `domain` using another layer or doing I/O, `application` using `adapters`, `ports` using `application` or `adapters`, or a module using another module's layers instead of its `mod.rs` |
| `names` | in a module of a unit, a layer that is a file; a `mod.rs` that holds, tests aside, more than its documentation, its `mod` lines and what it re-exports; a file of `ports/` without exactly one trait, or without its name; an adapter of a port not named after it, such as `postgres_key_store.rs`, or whose type has other words; or an adapter that serves HTTP not named `..._routes.rs`. The modules in `tools/checks/src/names/old.rs`, written before the check, are not judged |
| `osv` | a known vulnerability in a lockfile |
| `secrets` | a secret anywhere in the history (betterleaks, by `betterleaks.toml`'s rules: its own, except an example signed request whose signature is all zero bytes) |
| `links`, `diagrams` | a broken link between files, or a Mermaid diagram that does not compile |
| `workflows` | a workflow file actionlint rejects |
| `dev:test` | `deploy/dev/compose.yaml` with an inline copy that differs from the repository's file, or without a protection of the root `compose.yaml`: a secret, a privilege, a network or an image's digest |
| `release:test` | the release's scripts leaving out an image, a processor, a label or a file, or signing what the registry does not serve; a rehearsal with a permission or a secret to publish with; or a job of the `release` workflow that does not wait for `RELEASES` |

`target/tools/bin/checks <check> <root>`, the binary of `tools/checks` that the tasks build, runs
the checks of the repository's own code on any repository root: it prints one `path:line: rule:
message` line per violation and exits 0 when there is none, 1 when there are violations and 2 when
the check cannot run.

## When it runs

GitHub Actions runs the same moon tasks at these moments:

| When | Workflow | What runs | What it holds back |
|---|---|---|---|
| Every push to a pull request | `pull-request.yml` | `moon ci` over what the change affects: every check above but `catalog`, plus `test`; `catalog` and the units' tests in PostgreSQL or OpenBao, in containers, only when the change affects them. Each job runs only the tasks it names and what they need, never a task that depends on them (`--downstream none`), so no end-to-end test runs | The pull request: its four jobs must pass before it enters `main` |
| Every pull request, when opened, pushed to or its title edited | `pull-request-title.yml` | `committed` over the subject the squash will write on `main`: the title followed by ` (#N)` | The pull request, like the four jobs above |
| Every push to `main` | `main.yml` | Saves the build cache and runs the end-to-end test (`e2e`); once releases are on, `release-please` also keeps the release pull request current | Nothing: the change is already on `main`, and a failure shows on its commit |
| Every night, only if `main` changed since the last successful night, or by hand | `nightly.yml` | Regardless of what changed: `catalog`, the PostgreSQL and OpenBao tests, `e2e`, `osv`, `secrets` and `workflows`. It also names `check`, `links-external` and `coverage`, which moon skips there, since those tasks are marked `runInCI: false` and GitHub Actions sets `CI` | Nothing: a failure shows on the run |
| By hand, from any branch | `release-rehearsal.yml` | Everything a release does but publish, through `release-candidate.yml`: `check` and `e2e`, whatever changed, the images for both architectures and the release's files ([releases.md](releases.md#rehearsing-a-release)) | Nothing: it publishes nothing |
| Every release tag, once releases are on | `release.yml` | The same `release-candidate.yml`, then the publication ([releases.md](releases.md)) | The release: nothing is published unless it passes |

The pre-commit hook formats the staged Rust and TypeScript files, runs the checks the staged files affect and scans
them for secrets; the commit-msg hook validates the message with `committed.toml`.

## The end-to-end tests

`moon run repo:e2e` runs the engine's end-to-end test on the local stack in Docker, each of its
files under a Compose project of its own, removed when it ends: the engine's own flows through its
APIs alone, a deploy of its fixtures, and a team project and an invitation project governed
through the governance API, their agent used by an end user and the feed followed by the operator
(`services/conductor/tests/e2e`, below). No test drives a browser, since the engine serves no page.

`services/conductor/tests/e2e` is the pnpm package `e2e`, run by Vitest through Vite+ with no
browser. Its clients of the platform, governance, operation, deploy and events APIs are generated
with orval, and the project format's types with json-schema-to-typescript, from the contracts (`repo:e2e-generate`, never committed). It also holds its helpers: the stack, the
walls and their probe, the search for secrets, the agent's sessions, the test model, the test app's
token exchange, the usage, the notes' turns and the measurements. A fixture, in `fixtures/`, is a manifest of the project
format and the plain JavaScript of one object with a function per tool; the harness (`bundle.ts`)
writes it as the one ES module the deploy API takes, which imports only the connector's `call`.
`deploys.test.ts` starts the stack under `engine-e2e-<pid>`: the operator creates a project trusting
the stack's Dex, sealing Dex's client secret for `vault` itself with HPKE, as an operator's tool
does; it gets a deploy credential and uploads the notes fixture, whose version runs with its changes
waiting and keeps exactly the fixture's manifest, compared in SQL as JSON; and once those changes
are approved, which the test writes as the Grants an approval writes, an unchanged second deploy has
nothing waiting. `flows.test.ts` then starts the stack under `engine-e2e-flows-<pid>`, with the
governance client it drives registered (`AIKUORA_CONDUCTOR_GOVERNANCE_CLIENTS`, which the local run
passes to conductor): the operator creates a team project and makes two people of the team issuer
its project admins, who sign in as that client with PKCE, the redirect read and never followed, and
turn the review setting on; a deploy naming the first admin, which only the second may approve, and
one naming no one, which needs both; the first enters both keys, sealed in the test with HPKE, and
adds the test app, whose end user asks the agent for a write that waits with its tree and leaves
once approved, recorded first, and leaves nothing when the record store refuses or the end user
rejects; a tool a later deploy adds is refused to that end user with 404, recorded with their
person, until both admins approve it; the operator follows the feed in `seq` order, its stream cut
and resumed after `Last-Event-ID`; an invitation project is governed through Dex's login form,
posted over HTTP; the walls, a client reconnecting, `conductor` and `egress` lost mid-answer, the
metering and both keys revoked follow; and two searches end it, one for every secret, governance
tokens, codes, PKCE verifiers and the engine's client assertions among them, in every log, row,
answer, prompt and event, and one for any note text, message, model answer, prompt, issuer, subject
or email in the feed's events and the operation API's answers. With `AIKUORA_E2E_MEASURE=1` it writes
its measurements to `target/e2e/flows/`. The files run one after another. Alone, against stacks they
start themselves, they run with `pnpm --filter e2e run e2e` after `moon run repo:e2e-generate`, or
one of them with its file's name after it.
