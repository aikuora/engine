# How does conductor know that a project's keys are in place?

This is the module `credentials`, in [`src/credentials`](../../services/conductor/src/credentials). It knows which keys a
project has, who entered them and who revoked them. It never has the keys: `vault` keeps them.

There are two kinds of key:

| Key | What it opens | How many can be live |
|---|---|---|
| A **connector's** | Another system that the project's tools call | One for each connector |
| A **model provider's** | A service that runs a model | One for each provider's name |

## How a key is entered

1. A project admin asks to enter it, as an [act](identity.md#how-an-important-act-asks-for-a-new-sign-in), and signs in again.
2. Their own program seals the key, so that only `vault` can open it.
3. credentials passes the sealed bytes to `vault`, which checks and keeps them.
4. Only then credentials marks the key as live. If there was another one, the new one takes its place.

```mermaid
sequenceDiagram
  participant B as the admin's program
  participant I as identity
  participant C as credentials
  participant V as vault
  participant R as record
  B->>I: I want to enter a key
  I-->>B: the project's public key and a ticket
  B->>B: seal the key
  B->>I: the sealed key, after signing in again
  I->>C: enter it, for this person
  C->>V: store it, unopened
  V-->>C: stored
  C->>C: mark it live
  C->>R: record who entered it
```

If `vault` refuses the key, nothing is kept.

## How a key is revoked

1. A project admin revokes it, and signs in again first.
2. From then on, no new call uses it.
3. If it was a connector's, the runs of its tools that were waiting or queued fail. If it was a model provider's, no run needs
   to fail: the next question for that model is refused.
4. `vault` deletes the key. If it cannot be reached, it is asked again each time someone looks at the revocation.

The revocation is `pending` until `vault` deleted the key and every call that was recorded with it is done. Then it is
`confirmed`. The calls take 90 seconds at most, and the questions for a model 11 and a half minutes, as
[record](record.md#how-long-an-answer-is-waited-for) explains.

## How a key is found when a call needs it

| Where the key stands | What it means |
|---|---|
| Live | The call may go on |
| Revoked | The last one entered was revoked |
| Missing | None was ever entered |

A model provider's key counts only for its kind, such as `openai`. If an admin enters a key of another kind under the same
name, the old one is revoked at that moment.

## Rules that always hold

- conductor never opens a key, and never asks `vault` for one.
- A key is live only after `vault` stored it.
- What an admin does with a key and its entry in the record are saved together.
- While a key is entered, revoked or deleted, the calls that need it wait. So deleting an old key never deletes a new one
  with the same name.
- A key belongs to a name and not to a version. A new version of the project keeps it.

## Data

| Table | What a row is |
|---|---|
| `connector_credential` | A key that was entered, of either kind: its name, who entered it, who revoked it, and when `vault` deleted it. Never its bytes |

## Who it works with

| It asks | For what |
|---|---|
| `identity` | Who the admin of a request is |
| `deploys` | The connectors and model providers that the newest version declares |
| `governance` | Which tools use a connector, to stop their runs |
| `runs` | Making the runs fail that a revoked key stops |
| `record` | Recording an entry or a revocation, and whether the calls that had left are done |

| Who asks it | For what |
|---|---|
| `identity` | Entering or revoking a key, after the new sign-in |
| `record` | Whether a key is live, just before a call leaves |
| `agents` | Whether the model provider's key is live, before asking the model |
| `deploys` | Whether each model provider that a version declares has its key |
| `governance` | Where a revoked key stands |

It also asks `vault` to store and delete the sealed keys.

## Where its attacks are tested

| Where | What it attacks |
|---|---|
| [`tests.rs`](../../services/conductor/src/credentials/tests.rs) | Finding a key in clear anywhere, entering one that is altered, reused or of another project, and using one after it was revoked |
| [`tests/models.rs`](../../services/conductor/src/credentials/tests/models.rs) | Entering a model provider's key as another kind |
