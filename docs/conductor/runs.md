# How does conductor run a tool?

This is the module `runs`, in [`src/runs`](../../services/conductor/src/runs). A **run** is one use of a tool, from the moment
someone asks for it until it ends. Each call that it makes to another system is a **step**.

runs does not execute anything. It keeps the queue, and `sandbox` runs the code. For each call, `sandbox` asks runs first.

## How a tool runs

1. An agent or an app asks for a tool, for a person. If each endpoint it uses has a Grant, the run is queued.
2. `sandbox` takes the oldest run in the queue, and starts the tool's code.
3. The tool wants to call another system. `sandbox` asks runs what to do, and runs saves the call as a step.
4. If the call reads, `sandbox` gets a signed request and sends it through `egress`.
5. If it writes, it waits. The run stops there and uses nothing until the person answers.
6. Once it is approved, the run is queued again and **starts from its first line**. The calls that it already made are answered from
   what was saved, so nothing is sent twice. It has the same input, and acts for the same person without asking for their token.
7. The tool ends, and its result goes to whoever asked.

For example, a tool reads a list and then adds a note:

| Attempt | The read | The write |
|---|---|---|
| First | It is sent, and its answer is saved | It waits for the person. The attempt ends |
| Second, once approved | The saved answer is given back. Nothing is sent | It is sent |

runs answers one of these for each call:

| Answer | What it means |
|---|---|
| `send` | It may leave, with this signed request. The request names the step and not its values |
| `replay` | It was already made. Here is its saved answer |
| `wait` | A person must approve it, or an earlier one |
| `refused` | It may not leave, and why |

## How a run and a step change

A run:

```mermaid
stateDiagram-v2
  [*] --> queued: someone asks for it
  queued --> running: sandbox takes it
  running --> waiting: a write waits for its approval
  waiting --> queued: approved
  waiting --> rejected: the person said no
  waiting --> expired: nobody answered in time
  waiting --> failed: its permission was taken back, or its script ended
  queued --> failed: its permission was taken back, or its script ended
  running --> succeeded
  running --> failed
  running --> diverged: it asked for something else than before
  running --> queued: sandbox stopped
```

A step:

```mermaid
stateDiagram-v2
  [*] --> allowed: it reads
  [*] --> waiting: it writes
  waiting --> allowed: approved
  waiting --> rejected: the person said no
  waiting --> expired: nobody answered in time
  allowed --> sent: recorded, once
  sent --> answered: its answer arrived
  sent --> uncertain: no answer is known
```

The person may answer before `sandbox` says that the attempt ended. Then the run goes straight to where the answer takes it.

## When a run is lost

`sandbox` may stop in the middle of a run. An approved write must not be lost for that:

1. A run is lent to `sandbox` for 30 seconds. Every 10 seconds, `sandbox` says which ones it still has.
2. runs looks for the ones that nobody has, and queues them again.
3. The third time in a row that a run is lost, it fails.

| The call that was under way | What happens when the run starts again |
|---|---|
| Was allowed, and not sent | It leaves |
| Was sent and answered | The tool gets the saved answer |
| Was sent, and no answer is known | It is `uncertain`. It is never sent again, and the run fails |

## How a script runs

An agent may write a script that calls its tools. The script is a run of its own, and each tool that it calls is another
run, for the same person. Each one needs its Grants and its approvals, as if the model had chosen it.

- A script makes 200 calls at most.
- When one of its tools waits for an approval, the script stops too. Later, it starts again from its first line, and gets the same
  answers, the same clock and the same random numbers as before.
- It also goes on with the same version of the code that runs scripts, even if the engine was updated meanwhile.
- If a tool is rejected, or nobody answers in time, the script ends.
- When a script ends, the runs that it left behind end too. One that was approved in a list may still leave.

### One tool with many inputs

A script can use one tool with many inputs at once, with `together`. Each input that the tool accepts becomes a run, and the script goes on when
all of them ended. If one fails, the others go on. The writes that wait are approved in
[lists](governance.md#how-many-writes-are-approved-at-once).

The script is told how each input ended:

| State | What happened |
|---|---|
| `done` | The tool returned |
| `taken_out` | The person took it out of the list, so it was not sent |
| `refused` | conductor refused it, or a call of it |
| `failed` | The tool failed |
| `uncertain` | It was sent, and no answer is known |
| `diverged` | It asked for something else than the first time |

## Rules that always hold

- A step is sent once, however many times its run starts.
- A tool's run always uses the version of the project that was the newest when it was asked for. A script's own run has no version.
- A run that asks for something else when it starts again is stopped, and nothing new is sent.
- A run makes 16 calls at most.
- What is approved is what leaves. The values are always written in one single form, so two readers cannot understand them differently.
- An approved step is checked again before it leaves. If its Grant was taken back meanwhile, it does not leave.
- Only the person that a run acts for can read it.

## Data

| Table | What a row is |
|---|---|
| `run` | One use of a tool: for whom, with what input, where it stands, and its result |
| `step` | One call of a run: to where, with what values, and where it stands |
| `script` | The text of a script, and what it needs to start again just as before |
| `script_component` | The code that runs scripts, kept while a script that began with it has not ended |

## Who it works with

| It asks | For what |
|---|---|
| `governance` | Whether a tool may be used, opening an approval, and cancelling those of runs that failed |
| `deploys` | Which compiled code a run must use |
| `identity` | Who the person of a request is, and whether their token still counts |
| `record` | Recording each start, each end and each refusal, and reading a saved answer |
| `trees` | The form of what a person is shown when a run waits |
| `agents` | Telling a session that its tool waits or has ended |

| Who asks it | For what |
|---|---|
| `agents` | Running a tool or a script, and how it ended |
| `governance` | Letting an approved step go on, or ending its run |
| `credentials` | Making the runs fail that a revoked key stops |
| `record` | Whether a call is an approved step of a run, and marking it as sent and answered |
| `deploys` | The names that a script reserves |
| `events` | Which tool and endpoint each entry is about |

## Where its attacks are tested

| Where | What it attacks |
|---|---|
| [`tests/steps.rs`](../../services/conductor/src/runs/tests/steps.rs) | Sending a step twice, or with other values than the approved ones |
| [`tests/calls.rs`](../../services/conductor/src/runs/tests/calls.rs) | Calling what a tool may not, out of order or too many times |
| [`tests/lost.rs`](../../services/conductor/src/runs/tests/lost.rs) | Losing a write, or repeating it, when `sandbox` stops |
| [`tests/versions.rs`](../../services/conductor/src/runs/tests/versions.rs) | Running the code of another version |
| [`agents`'s `tests/scripts/attacks.rs`](../../services/conductor/src/agents/tests/scripts/attacks.rs) | A script that does more than its agent may |
| [`deploys`'s `tests/isolation.rs`](../../services/conductor/src/deploys/tests/isolation.rs) | A project's process taking another project's runs |
