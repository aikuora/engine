# How does conductor receive a new version of a project?

This is the module `deploys`, in [`src/deploys`](../../services/conductor/src/deploys). It keeps each version that a
builder uploads, has it built, and says what in it waits for a project admin.

A version comes with a **manifest**, the file that declares what the project has:

| What it declares | What it is |
|---|---|
| **Connector** | Another system that the project's tools call, with its address and the kind of key it needs |
| **Endpoint** | One call that a connector accepts, and whether it reads or writes |
| **Tool** | Something that an agent or an app can ask for, and the endpoints it uses |
| **Agent** | Its instructions, its model and the tools it may choose |
| **Model provider** | A service that runs a model, and its kind: `anthropic` or `openai` |
| **Component** | A piece of an app's screen that an agent may fill with data |

Its exact format is the [project format](../../contracts/external/project.schema.json).

## How a version is deployed

1. A builder uploads the version with a deploy credential. It gets the next number and starts as `building`.
2. `sandbox` takes the oldest version that is building, and builds it.
3. It sends the compiled code (the component), and then the manifest it read, with the hash of that code.
4. deploys checks the manifest and the hash. If both are right, the version becomes `active`.
5. It compares the manifest with what the admins already approved. What is new or different waits for one.

```mermaid
stateDiagram-v2
  [*] --> building: a builder uploads it
  building --> active: its manifest and its code are right
  building --> refused: the build failed, or its manifest breaks the format
```

If `sandbox` stops in the middle of a build, the version is still `building`, so it is taken again.

The newest active version is the one the project runs. A run that was already asked for keeps the version it was
asked with.

## How it finds what waits for an admin

| What changed | Does it wait? |
|---|---|
| A connector is new, or its address or kind of key changed | Yes |
| An endpoint is new, or its method, path, effect or fields changed | Yes |
| A tool is new, or uses an endpoint that it did not use | Yes |
| Something was removed | No |
| A text changed, such as a tool's description | No |
| A connector or an endpoint that no tool uses | No, because nothing can call it |
| A model provider is new | No. An admin accepts it when they enter its key |

For example, a version that only changes an agent's instructions waits for no one.

## How a manifest is checked

An unknown field refuses the whole version, and the answer names it. These are the main limits:

| What | Its limit |
|---|---|
| The manifest | 256 KiB |
| Model providers, and agents | 16 of each |
| An agent's tools | 64 |
| An agent's instructions | 32 KiB |
| A tool's input schema | 16 KiB |
| An agent's components | 32 |
| The compiled code | 64 MiB |

An agent that writes scripts cannot have a tool named `run_script` or `together`, or as a word that Python reserves, because its scripts call
each tool as a function.

## Rules that always hold

- A version never changes once it is active or refused.
- A version becomes active only with the very code its build named, by its hash.
- An upload belongs to the project of its deploy credential.
- A deploy that changes nothing that needs approval waits for no one.
- A version and its entry in the record are saved together.

## Data

| Table | What a row is |
|---|---|
| `version` | A version: its number, its state, its manifest, what waited when it was built, and who deployed it |
| `version_artifact` | The compiled code of a version, and its hash |

## Who it works with

| It asks | For what |
|---|---|
| `tenancy` | Whether a deploy credential is valid, and how many admins the project has |
| `identity` | Who the admin of a request is, and who approved each version |
| `governance` | What was already approved, and which approvals a version still needs |
| `credentials` | Whether the key of a model provider is entered |
| `runs` | The names that a script reserves, so no tool takes them |
| `trees` | The parts of a screen, and checking a component's schema |
| `record` | Recording each upload and how each build ended |

| Who asks it | For what |
|---|---|
| `governance` | The newest version, and what its tools use |
| `credentials` | The connectors and model providers that the newest version declares |
| `agents` | An agent of the newest version, with its model and tools |
| `runs` | The hash of a version's compiled code |
| `record` | The model that an agent should use |

## Where its attacks are tested

| Where | What it attacks |
|---|---|
| [`tests.rs`](../../services/conductor/src/deploys/tests.rs) | Deploying with another project's credential |
| [`tests/components.rs`](../../services/conductor/src/deploys/tests/components.rs) | Replacing the code of a version that is already active, and naming other code |
| [`tests/isolation.rs`](../../services/conductor/src/deploys/tests/isolation.rs) | A project's process reaching another project's builds, code and runs |
| [`domain/tests.rs`](../../services/conductor/src/deploys/domain/tests.rs) | Manifests that break the format or its limits |
