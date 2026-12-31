# How does conductor know which unit is asking?

This is the module `callers`, in [`src/callers`](../../services/conductor/src/callers). It guards conductor's internal
address, the one for the engine's own units. Before a request is read, it checks its key and lets in only the
caller that the route answers.

## How each caller is known

| Caller | The key it shows | What it may ask |
|---|---|---|
| `sandbox`'s main process | The one it shares with conductor | Which projects have work, and reporting what a project's process was not allowed to do |
| The process of one project, inside `sandbox` | That project's own key | The work of that project, and nothing of any other |
| `egress` | The one it shares with conductor | Recording a call, and its answer |

A project's process runs a builder's code, so it never gets `sandbox`'s key. It gets one that opens only its
own project.

## How a project gets its own key

Nobody hands it out. `sandbox` and conductor both compute it from two things: `sandbox`'s key and the
project's id (an HMAC-SHA256). So both arrive at the same key, conductor keeps nothing for each project, and a
project cannot work out another's.

## How a request is answered

1. The request comes with a key, as `Authorization: Bearer`.
2. callers looks only at the path, and knows from it which caller the route answers.
3. It compares the keys.

| The key | The answer |
|---|---|
| Is the one of that caller | The request goes on |
| Is missing, or is no one's | `401` |
| Is another caller's | `403` |

## Rules that always hold

- Each internal route answers one caller, and no other.
- The key is checked before the body is read or the database is asked.
- conductor does not keep the keys of `sandbox` and `egress` as they are, only what it needs to check them.
- How long a comparison takes says nothing about the right key.
- `sandbox` and `egress` never share a key: conductor refuses to start.

## Data

It owns no table. It reads the two keys when conductor starts.

## Who it works with

It asks no other module, and no other module asks it. `conductor serve` puts it in front of every internal route,
whichever module answers it.

## Where its attacks are tested

| Where | What it attacks |
|---|---|
| [`tests.rs`](../../services/conductor/src/callers/tests.rs) | Each route with another caller's key, and with none |
| [`domain/tests.rs`](../../services/conductor/src/callers/domain/tests.rs) | A project's key on another project's routes, and two callers with the same key |
| [`deploys`'s `tests/isolation.rs`](../../services/conductor/src/deploys/tests/isolation.rs) | A project's process reaching another project's work |
