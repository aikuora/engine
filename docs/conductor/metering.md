# How does conductor know how much was used?

This is the module `metering`, in [`src/metering`](../../services/conductor/src/metering). It counts what each project uses, and for
which person. It does not know prices, and it stops nobody.

## How usage is counted

Something is counted when `record` writes that it happened, in the same change. So what is counted always matches the record.

| Meter | What it counts | When |
|---|---|---|
| `model_tokens` | The tokens that a model read and wrote | When its answer is recorded |
| `executions` | Each tool that ran, and each call to another system | When the run starts for the first time, and when the call is recorded |
| `compute` | The milliseconds that `sandbox` spent on each attempt of a run | When the attempt ends |

A run that starts again counts its tool only once. A script is not counted, but each tool that it calls is. Its compute is counted at each attempt, because it was used. An attempt that is lost with its `sandbox` counts none.

Tokens are counted by kind, as the provider reported them:

| Kind | What it is |
|---|---|
| `input` | All that the model read |
| `cache_read`, `cache_write` | The part of `input` that the provider read from its cache, or wrote to it |
| `output` | All that the model wrote |
| `reasoning` | The part of `output` that the model used to think |

So the total is `input` plus `output`. Adding the other kinds would count them twice.

## How usage is read

The operator asks for a period of one project. The answer has the total of each kind, and how much of it each person used. The
period includes its first moment and not its last, so two periods in a row count nothing twice.

## Rules that always hold

- Each thing is counted once, even if it is asked again or reported again.
- What a provider did not report is not invented: it has no row.
- A question for a model whose answer was lost counts no tokens.
- Usage belongs to the person who asked.
- Only the operator that made a project reads its usage.
- A count is never changed or deleted. It is kept apart from the record, whose entries may be deleted after a year.

## Data

| Table | What a row is |
|---|---|
| `usage` | How much one entry of the record used, of one kind, and for whom |

## Who it works with

| It asks | For what |
|---|---|
| `tenancy` | Whether the project belongs to the operator who asks |

| Who asks it | For what |
|---|---|
| `record` | Counting what an entry used |
| `agents` | The tokens of each answer, for the operator's trace |
| `events` | What each entry used, for the feed of events |

## Where its attacks are tested

| Where | What it attacks |
|---|---|
| [`tests.rs`](../../services/conductor/src/metering/tests.rs) | Counting twice after a retry, for another project, or reading another operator's usage |
| [`record`'s `tests/model_calls.rs`](../../services/conductor/src/record/tests/model_calls.rs) | Counting the tokens of one answer twice, or as another kind |
| [`domain/tests.rs`](../../services/conductor/src/metering/domain/tests.rs) | Kinds, rounding and periods |
