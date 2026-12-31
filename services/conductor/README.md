# conductor

conductor decides what an AI may do. It runs a project's agents, asks a person before anything is
changed outside, and keeps a record of every action.

It serves no page: apps, the `aikuora` command and a project's admins use it through its APIs.

It serves these flows:

- **The governed write:** an agent wants to change something in another system, and the person who asked
  approves that exact change before it leaves.
- **The deploy:** a builder uploads a new version of a project, and conductor finds what in it needs
  approval.
- **Governing a project:** a project admin approves what a version may do, enters its keys, and takes
  back a permission.

## How it works

For example, a person asks an agent to add a note to another system:

1. The app sends the person's message. It comes with a **platform token**, which says who the person is.
2. conductor asks the model what to do, through `egress`, the only unit that reaches the outside. The
   model chooses the tool `add_note`.
3. conductor checks that a project admin allowed that tool to use that system. This permission is a
   **Grant**.
4. It puts the tool in a queue, as a **run**. `sandbox`, the unit that runs a builder's code apart from
   everything else, takes it.
5. The tool wants to call the other system. Each call is a **step**, and `sandbox` asks conductor first.
   A call that only reads goes on. One that writes waits.
6. The person sees exactly what would be sent, and approves it.
7. The run starts again from its first line. The calls it already made are answered from what conductor
   saved, so nothing is sent twice.
8. `egress` shows conductor the call. conductor writes it in the record, and only then `egress` sends it.
9. `egress` reports the answer. conductor records it, counts what it used, and the agent goes on.

Its twelve modules answer four questions. Each box is one of them:

```mermaid
flowchart LR
  people(["apps, admins, builders, operators"])
  sandbox(["sandbox: runs the tools"])
  egress(["egress: the only way out"])
  vault(["vault: the sealed keys"])
  subgraph conductor
    who["Who is asking? tenancy, identity, callers"]
    may["What is allowed? deploys, governance, credentials"]
    does["What is running? agents, runs, trees"]
    was["What happened? record, metering, events"]
  end
  people -- "a token or a credential" --> who
  who -- "a known person" --> may
  who -- "a known person" --> does
  does -- "may this call leave?" --> may
  may -- "an approved step goes on" --> does
  does -- "each start and end" --> was
  may -- "each approval and refusal" --> was
  sandbox -- "asks for work and for each call" --> does
  does -- "a question for the model" --> egress
  egress -- "a call about to leave, and its answer" --> was
  may -- "sealed keys, unopened" --> vault
```

Each module has a page of its own, which also says which modules it asks and which ask it. Several ask each other in both
directions, such as `runs` and `governance`.

| Module | What it is responsible for | More |
|---|---|---|
| **Who is asking?** | | |
| `tenancy` | Projects, the operators that make them, the sign-in providers and apps each one trusts, and its admins | [tenancy](../../docs/conductor/tenancy.md) |
| `identity` | Signs people in, and gives and checks their tokens. It also asks for a new sign-in before an important act | [identity](../../docs/conductor/identity.md) |
| `callers` | Tells `sandbox`, `egress` and each project's process apart, by their keys | [callers](../../docs/conductor/callers.md) |
| **What is allowed?** | | |
| `deploys` | The versions of a project, how each build ended, and what in a version waits for approval | [deploys](../../docs/conductor/deploys.md) |
| `governance` | Grants, the approval of each write, and taking a Grant back | [governance](../../docs/conductor/governance.md) |
| `credentials` | Whether each key a project needs is entered, live or revoked. Never the key itself | [credentials](../../docs/conductor/credentials.md) |
| **What is running?** | | |
| `agents` | Conversations with an agent: their messages, and each turn between the model and its tools | [agents](../../docs/conductor/agents.md) |
| `runs` | Each tool or script that runs, and each call it makes | [runs](../../docs/conductor/runs.md) |
| `trees` | What a person is shown: an approval, a list of writes to approve, or a screen that an agent made | [trees](../../docs/conductor/trees.md) |
| **What happened?** | | |
| `record` | The record of every action. It has the last word before a call leaves | [record](../../docs/conductor/record.md) |
| `metering` | How much was used, by project and by person | [metering](../../docs/conductor/metering.md) |
| `events` | A copy of the record, without content, for the operator to follow | [events](../../docs/conductor/events.md) |

## Rules that always hold

**About what leaves**

- No call to another system leaves without a Grant that applies, a live key and an entry in the record.
- No question leaves for a model without a live key and an entry in the record.
- A write leaves only after its exact content was approved by the person who asked, and only once.
- Neither the model nor a tool can approve anything.
- A call to another system whose answer is not known is never sent again.
- Once a Grant or a key is revoked, no new call uses it.

**About who asks**

- Each action belongs to a person, never to an agent or a model.
- A person reads only their own conversations, tools and approvals. Anyone else is told they do not exist.
- conductor never opens a key. It passes the sealed bytes to `vault`.
- A cookie is never a credential for governing.

**About what is kept**

- What happened and its record entry are saved together, or neither is. The exception is the runs that a revocation stops:
  they fail first, and their entries are written right after.
- An entry is never changed. Only the retention role, which conductor does not have, may delete one, once it is a year old.
- Whoever reads a project's data sees only the rows of that project. The events are the exception: an operator
  reads those of all the projects it runs, and of no other.
- A project admin signs in again before each important act. Revoking a Grant is the exception, so that it is fast.

## API

conductor listens on two addresses. The first is for people and their programs:

| API | Who uses it | What they show | What it is for |
|---|---|---|---|
| [Platform](../../contracts/external/platform.openapi.json) | An app, for its end user | A platform token | Conversations, tools and approvals, and trading the user's sign-in for that token |
| [Governance](../../contracts/external/governance.openapi.json) | A project admin | A governance token | Approving a version, entering keys, revoking, and the apps of a project |
| [Operation](../../contracts/external/operation.openapi.json) | Whoever runs the engine | The operator's credential | Making projects and deploy credentials, and reading what was used and the steps of each conversation |
| [Events](../../contracts/external/events.openapi.json) | Whoever runs the engine | The operator's credential | Following what happens, without its content |
| [Deploy](../../contracts/external/deploy.openapi.json) | A builder | A deploy credential, for one hour | Uploading a version and seeing what it waits for |

The second is only for the engine's own units:

| API | Who uses it | What it is for |
|---|---|---|
| [Work](../../contracts/internal/work.openapi.json) | `sandbox` | Taking runs and builds, asking for each call, and reporting how they ended |
| [Record](../../contracts/internal/record.openapi.json) | `egress` | Recording a call before it is sent, and its answer after |

conductor also owns the [project format](../../contracts/external/project.schema.json), which says what a
version may declare. It signs a [request](../../contracts/internal/signed-request.openapi.json) for each
call, so that `egress` and `vault` know the call was decided here.

It uses two APIs of other units: `vault`'s for [credentials](../../contracts/internal/credential.openapi.json),
and `egress`'s for [sign-in providers and models](../../contracts/internal/outbound.openapi.json).

These documents are generated from the code of each route, and a test fails if they differ. They have every status and body.

## Data

conductor has a PostgreSQL database of its own. Row-level security, PostgreSQL's filter on the rows a role may see, confines
each query of a project's data to that project. The background jobs ask only which projects have something to do, and one of them deletes the old events of all. These are its
main tables:

```mermaid
erDiagram
  project ||--o{ version : "deploys"
  project ||--o{ person : "knows"
  version ||--o{ tool_grant : "is approved as"
  person ||--o{ session : "opens"
  session |o--o{ run : "starts"
  run ||--o{ step : "makes"
  step ||--o| approval : "waits for"
  step |o--o{ record_entry : "is recorded as"
  record_entry ||--o{ usage : "counts"
  record_entry ||--o| event : "is copied as"
```

| Module | Tables it owns |
|---|---|
| `tenancy` | `operator_credential`, `project`, `trusted_provider`, `app_client`, `invitation`, `project_admin`, `claimed_admin`, `deploy_credential` |
| `identity` | `person`, `sign_in`, `governance_token`, `act` |
| `deploys` | `version`, `version_artifact` |
| `governance` | `tool_grant`, `approval`, `project_review`, `changes_review` |
| `credentials` | `connector_credential` |
| `agents` | `session`, `session_event` |
| `runs` | `run`, `step`, `script`, `script_component` |
| `trees` | `interface_tree` |
| `record` | `record_entry`, `record_content`, `chain_head` |
| `metering` | `usage` |
| `events` | `event`, `feed_head`, `feed_floor` |

`callers` owns none. Each module's page explains its tables. [`database/roles.sql`](database/roles.sql) makes the database's
roles. [`catalog.json`](catalog.json) names them, with the few exceptions to the rule of one project. The `catalog` check compares it
with the database that the migrations make.

## Configuration

| Command | What it does |
|---|---|
| `conductor migrate` | Updates the database |
| `conductor install` | Makes the operator's credential the first time, and prints it. It is shown only then |
| `conductor serve` | Serves the APIs, moves the agents' turns forward and writes the events |

Each one refuses to start when a setting it needs is missing or invalid. Every name starts with
`AIKUORA_CONDUCTOR_`.

A SIGTERM tells `conductor serve` to stop. It ends its event streams, and each app opens its own again. The other requests under way
have a short time to get their answers, which [`link`](../../crates/link/README.md) sets. An agent's turn that was left halfway
[goes on later](../../docs/conductor/agents.md), and so does [a run](../../docs/conductor/runs.md#when-a-run-is-lost).

**Where it listens and what it reaches**

| Variable | What it holds |
|---|---|
| `PLATFORM_ADDRESS` | Where people's APIs listen; `0.0.0.0:8080` by default |
| `INTERNAL_ADDRESS` | Where the units' APIs listen; `0.0.0.0:8081` by default |
| `PUBLIC_URL` | The engine's address as a browser sees it. `https`, except on this machine |
| `DATABASE_URL` | PostgreSQL, as the role that owns nothing; for `serve` and `install` |
| `MIGRATION_DATABASE_URL` | PostgreSQL, as the role that owns the tables; only for `migrate` |
| `VAULT_URL`, `EGRESS_URL` | The other two units. `https`, except on this machine |

**Files with keys and certificates**

| Variable | What the file holds |
|---|---|
| `TLS_CERT_FILE`, `TLS_KEY_FILE` | The certificate of the units' address, and its key |
| `CA_FILE` | The only authority trusted for `vault` and `egress` |
| `VAULT_KEY_FILE`, `EGRESS_KEY_FILE` | The keys conductor shows to `vault` and to `egress` |
| `SANDBOX_KEY_FILE`, `RECORD_KEY_FILE` | The keys `sandbox` and `egress` show to conductor |
| `TOKEN_KEYS_FILE` | The one or two keys that sign people's tokens |
| `REQUEST_KEYS_FILE` | The one or two keys that sign each call |
| `ENGINE_KEY_FILE` | The engine's own key, which proves who it is to the team issuer |

A file of signing keys has one per line, an Ed25519 private key in PKCS#8 and base64, as `tools/keys` makes it.
When there are two, the first one signs and both are accepted. So a key is changed in three deploys, without a stop:

1. Add the new key second. A key of `REQUEST_KEYS_FILE` also needs its public half in `egress` and `vault`, before it signs.
2. Move it first, so that it signs.
3. Remove the old one, once what it signed has expired: the longer of the two token lifetimes for a token, and 150
   seconds for a call.

conductor reaches PostgreSQL only over TLS, unless it is on this machine. So both database addresses need
`sslmode=verify-full`, and `sslrootcert` with the file of the authority to trust.

**Who may sign in**

| Variable | What it holds |
|---|---|
| `GOVERNANCE_CLIENTS` | The programs a project admin may govern with, each with the addresses it may come back to; none by default |
| `TEAM_ISSUER` | The sign-in provider of the builder's own team; none by default |
| `LOCAL_ISSUERS` | `true` lets a project trust a provider on this machine; only for local use |

The first two are JSON. This one registers a program that runs in a browser, so it also lists the address it calls from:

```json
[{ "id": "admin-web", "redirect_uris": ["https://admin.acme.example/signed-in"], "origins": ["https://admin.acme.example"] }]
```

And this is a team's provider, with the engine's id there:

```json
{ "issuer": "https://id.acme.example", "client_id": "aikuora" }
```

**How long things last**

| Variable | What it limits | Default | At most |
|---|---|---|---|
| `TOKEN_LIFETIME` | A platform token | `15m` | `1h` |
| `GOVERNANCE_TOKEN_LIFETIME` | A governance token | `15m` | `1h` |
| `APPROVAL_LIFETIME` | How long a write waits for its approval | `24h` | `168h` |
| `MODEL_CALL_TIME` | A model's answer. It must equal `egress`'s own setting | `600s` | `600s` |
| `EVENTS_RETENTION` | How long an event is kept, at least `1d` | `30d` | |

## Security

Most of conductor is a sensitive zone. The attacks are listed in the system's direction repository, in the
file of each zone, and each test is named as the attack it stops. Each module's page says what its tests attack:

| Zone | Its attacks | Where they are tested |
|---|---|---|
| Who each person is | `security/identity.md` | [`src/identity/tests`](src/identity/tests) |
| Approvals and permissions | `security/approvals.md` | [`src/governance/tests.rs`](src/governance/tests.rs), [`src/governance/tests`](src/governance/tests), [`src/runs/tests`](src/runs/tests), [`src/agents/tests`](src/agents/tests) |
| Keys | `security/credentials.md` | [`src/credentials/tests.rs`](src/credentials/tests.rs), [`src/credentials/tests`](src/credentials/tests) |
| The record | `security/action-record.md` | [`src/record/tests.rs`](src/record/tests.rs), [`src/record/tests`](src/record/tests) |
| What each project and operator sees | `security/organization-isolation.md` | [`src/events/tests`](src/events/tests), [`src/tenancy/tests`](src/tenancy/tests) |
| What was used | `security/metering.md` | [`src/metering/tests.rs`](src/metering/tests.rs), [`src/record/tests`](src/record/tests) |
| A builder's code | `security/code-isolation.md` | [`src/deploys/tests`](src/deploys/tests), [`src/record/tests`](src/record/tests) |

[The end-to-end test](tests/e2e/flows.test.ts) goes through the flows on a running engine, and attacks its networks and its stored data.

The record does not yet detect a change made directly in the database: its entries are numbered, but not sealed.

## Use cases

The three that cross the most modules are here. The others are in each module's page.

An agent uses a tool that writes:

```mermaid
sequenceDiagram
  participant P as the person's app
  participant A as agents
  participant R as runs
  participant G as governance
  participant S as sandbox
  P->>A: a message
  A->>A: ask the model, which chooses a tool
  A->>R: run this tool, for this person
  R->>G: does a Grant allow it?
  R->>R: queue its run
  S->>R: take the run
  S->>R: may this call leave?
  R->>G: it writes: open its approval
  R->>A: tell the conversation what waits
  R-->>S: wait
  P->>G: approve it
  G->>R: queue the run again
  S->>R: take it again, and ask for the same call
  R-->>S: send, with a signed request
```

That call leaves:

```mermaid
sequenceDiagram
  participant E as egress
  participant C as record
  participant R as runs
  participant G as governance
  participant K as credentials
  participant M as metering
  E->>C: a signed request, about to leave
  C->>G: does its Grant still apply?
  C->>K: is its key still live?
  C->>R: is it an approved step, not sent yet?
  C->>R: mark it sent
  C->>M: count one call
  C-->>E: recorded: send exactly this
  E->>C: the answer
  C->>R: mark the step answered
```

A project admin approves what a new version may do:

```mermaid
sequenceDiagram
  participant B as the admin's program
  participant I as identity
  participant G as governance
  participant D as deploys
  participant C as record
  B->>D: what waits for approval?
  B->>I: I want to approve this version
  I-->>B: sign in again first
  B->>I: here is the new sign-in
  I->>G: approve it, for this person
  G->>D: is it still the newest version?
  G->>G: write a Grant for each use
  G->>C: record who approved
  I-->>B: done
```
