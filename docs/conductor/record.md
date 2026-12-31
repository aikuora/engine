# How does conductor keep a record of every action?

This is the module `record`, in [`src/record`](../../services/conductor/src/record). It writes down what happened, who asked for it
and who allowed it. It also has the last word: a call leaves only after it was written here.

## How a call leaves

1. `egress` is about to send a call. It shows conductor the signed request, and waits.
2. record checks everything again: the run is running, its Grant applies, its key is live, and this very step was let out and not sent yet.
3. It writes the entry and marks the step as sent, together.
4. Only then does `egress` send it, exactly as the answer says.
5. `egress` reports the answer, or that it does not know if the call arrived. record writes that too.

```mermaid
sequenceDiagram
  participant E as egress
  participant C as record
  participant G as governance and credentials
  participant R as runs
  E->>C: this call is about to leave
  C->>G: is it still allowed, with a live key?
  C->>R: is it a step that was let out and not sent?
  C->>C: write the entry
  C->>R: it was sent
  C-->>E: send exactly this
  E->>C: this was the answer
  C->>R: it was answered
```

If any check fails, `egress` gets a refusal and sends nothing.

A question for a model leaves the same way. record checks that it is the one its turn is asking now, that it goes to the model that the
newest version declares, and that the provider's key is live.

## How long an answer is waited for

An answer may never arrive. Then the call is marked `uncertain`, and an answer that arrives later is refused.

| What left | When it may be marked uncertain |
|---|---|
| A call to another system | After 90 seconds, when a revocation needs to know |
| A question for a model | After 11 and a half minutes: the 10 that the model may take, and 90 seconds for the units to talk |

## How each action is written down

An entry has a kind, a time and a number in its project. These are the main kinds:

| About | What is written |
|---|---|
| Calls and questions for models | When each one leaves, its answer, its failure, or that no answer is known |
| Runs | The first start, each time it stops to wait, and its end |
| Approvals | When one opens, and its answer or its expiry |
| What an admin does | Approving a version, entering or revoking a key, revoking a Grant, apps, and the review setting |
| What an operator does | Making a project, and issuing a deploy credential |
| Versions | Each upload, and how its build ended |
| Refusals | What someone tried and was not allowed to do, and why |
| A project's code | What it tried to reach outside its walls, as `sandbox` reports it |

An entry names people by their id. A refused sign-in is the exception: that person has no id, so it keeps their provider and subject.

The content of an entry, such as the body of a call, is kept apart. So it can be erased for privacy, and what happened stays written. The database
has a function for that, but nothing in conductor calls it yet.

## How entries are numbered

Each project numbers its entries from 1, in the order they are saved, with no gaps. If a number were missing, an entry would be missing.

To number one, record holds the project's last number until the whole change is saved. So whoever writes an entry holds
first every other row it needs, and writes the entry last. Two changes at once never wait for each other forever.

## Rules that always hold

- Nothing leaves without its entry.
- What happened and its entry are saved together, or neither is. The exception is the runs that a revocation stops:
  they fail first, and their entries are written right after.
- conductor cannot change or delete an entry. Only the retention role deletes one, once it is a year old.
- A key never reaches the record. `egress` strikes it from the answers.
- A call has one entry when it leaves and one for how it ended, never two.
- A person's refusals are recorded up to five an hour, so nobody can fill the record. The answer is the same after that, so it does not say that
  the limit was reached. A refused sign-in is the exception: its reason becomes `limited`.

The record cannot tell yet if someone changed it directly in the database. Each entry is numbered, but not sealed.

## Data

| Table | What a row is |
|---|---|
| `record_entry` | Something that happened, who asked, who allowed it, and its number |
| `record_content` | The content of an entry, apart from it |
| `chain_head` | The last number of each project |

## Who it works with

| It asks | For what |
|---|---|
| `governance` | Whether a Grant applies, and who approved a write |
| `credentials` | Whether a key is live |
| `runs` | Whether a call is a step that may leave, for whom it acts, and marking it |
| `deploys` | The model that an agent uses in the newest version |
| `agents` | Whether a question for a model is the current one of its turn, and queuing the turn when its answer arrives |
| `metering` | Counting what each entry used |
| `identity` | Whether a person's token still counts, before recording that they were refused |

| Who asks it | For what |
|---|---|
| `tenancy` | Recording what an operator makes |
| `identity` | Recording a redeemed invitation, an app added or removed, and a refused sign-in |
| `deploys` | Recording each upload and how its build ended |
| `governance` | Recording what is approved, refused or revoked, and whether every call that a revocation covers is done |
| `credentials` | Recording a key that is entered or revoked, and the same about its calls |
| `runs` | Recording each start, end and refusal, and the saved answer of a step |
| `agents` | What a model already answered, and recording a refused request |
| `events` | The entries, to copy them without their content |

## Where its attacks are tested

| Where | What it attacks |
|---|---|
| [`tests.rs`](../../services/conductor/src/record/tests.rs) | Recording a call that was not allowed, twice, or while its permission is taken back |
| [`tests/model_calls.rs`](../../services/conductor/src/record/tests/model_calls.rs) | Asking a model out of turn or without a key, and reporting an answer twice |
| [`tests/chain.rs`](../../services/conductor/src/record/tests/chain.rs) | Leaving a gap in the numbers when many write at once |
| [`tests/walls.rs`](../../services/conductor/src/record/tests/walls.rs) | A project's process forging what its walls refused |
| [`runs`'s `tests/steps.rs`](../../services/conductor/src/runs/tests/steps.rs) | Sending a step twice, or with other values |
