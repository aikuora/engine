# How does conductor carry on a conversation with an agent?

This is the module `agents`, in [`src/agents`](../../services/conductor/src/agents). An **agent** is what a project
declares: instructions, a model and the tools it may use. This module keeps each conversation with one, and moves it forward.

| Word | What it is |
|---|---|
| **Session** | A conversation of one person with one agent |
| **Turn** | All that happens from a person's message until the agent has answered it |
| **Event** | Something that is kept of a session: a message, an answer, a tool that was used |

## How a turn goes

1. The person's message starts the turn. agents saves it, and answers the app at once.
2. It asks the model what to do, through `egress`. The model gets the conversation so far and the tools it may choose.
3. If the model answers with text, the turn ends.
4. If it chooses tools, they run one after another. Each one is a run of the module `runs`, for the same person.
5. When a tool ends, the model gets its result, and the turn goes back to step 2.

```mermaid
sequenceDiagram
  participant P as the person's app
  participant A as agents
  participant E as egress
  participant R as runs
  P->>A: a message
  A-->>P: saved
  loop until the model answers without choosing a tool
    A->>E: what now?
    E-->>A: a text, or a tool to use
    A->>R: run this tool, for this person
    R-->>A: how it ended
  end
  A-->>P: the turn ended
```

While a tool runs or waits for an approval, the turn holds nothing. The end of the run queues it again, even hours later.

## How a turn ends

The turn always says why it ended:

| Reason | What happened |
|---|---|
| `answered` | The model answered |
| `too_many_answers` | The model was asked 16 times without ending |
| `too_many_tool_calls` | One answer chose more than 16 tools |
| `turn_too_long` | 15 minutes passed, without counting the waits, or the turn was left halfway three times |
| `output_limit` | The answer was longer than the model may write. The conversation does not keep it, but the record does |
| `key_missing`, `key_revoked` | The model provider has no live key |
| `provider_failed` | The provider failed. The event says how |
| `agent_gone` | The newest version no longer has that agent |

## How a problem with the model is handled

| What happened | What agents does |
|---|---|
| The provider is busy or down, and no text was shown yet | It asks again, 3 times at most, waiting a little longer each time |
| The conversation is too long for the model | It asks once more, without the oldest half of the earlier turns |
| conductor stopped while the model answered | It reads the answer from the record. It never asks twice for what was already answered |
| The answer was lost | It asks again. If part of the text was shown, it says that it was dropped |
| A new version of the project became the newest just then | It asks again, as that version says |
| Anything else | The turn ends |

In all, it asks 4 times at most for one answer.

## How several copies of conductor share the work

Several copies (replicas) of conductor may run at once. One of them takes a queued turn, and holds it for 30 seconds at a time. If
it stops, another one goes on from what was saved. The first one can no longer write anything in that turn.

## How the app follows a session

The app opens a stream and receives each event in order. If it is cut, it says the last event it had and goes on from there.
The text of an answer also arrives while the model writes it. That live text is not kept: the whole answer is.

A session may have 8 streams open on each copy of conductor. A stream closes when its token stops counting.

## How an agent answers with a screen

A model can use the tool `show` to answer with a table, a record or a component of the builder's own app, and not only
with text. Nothing runs and nothing leaves conductor, so it needs no permission. The person's app gets the screen, and also the same
content as text, for an app that cannot draw it. [trees](trees.md#how-an-agents-screen-is-read) checks what the model wrote.

## How an agent writes a script

If its version allows it, an agent can write a short Python script that calls its tools. agents offers the model the tool
`run_script`, and hands the script to [runs](runs.md#how-a-script-runs). Each tool that it calls needs the same permissions as always.

## Rules that always hold

- Each tool acts for the person of the session, never for the agent or the model.
- Neither the model nor a tool can answer an approval. A person does it, from an app.
- Only the person who opened a session can read it, write in it or follow it.
- A message that is sent twice is kept once.
- A turn that is taken up again repeats nothing that was already done.
- The tools of a turn are fixed when it starts. A deploy in the middle does not change them.
- The operator can see each step of a session, but never what was said in it.

## Data

| Table | What a row is |
|---|---|
| `session` | A conversation: its agent, its person, where it stands, and the turn that is under way |
| `session_event` | One event of a session, with its place in it |

## Who it works with

| It asks | For what |
|---|---|
| `deploys` | The agent, its model and its tools, as the newest version declares them |
| `identity` | Who the person of a request is, and whether their token still counts |
| `credentials` | Whether the model provider's key is live |
| `runs` | Running a tool or a script, and how it ended |
| `trees` | Checking and keeping the screens that a model shows |
| `record` | What the model already answered, and recording a refused request |
| `metering` | How many tokens each answer used, for the operator's trace |
| `governance` | The form of a tool's name, and that a tool has no Grant |
| `tenancy` | Whether the project belongs to the operator who asks for a trace |

| Who asks it | For what |
|---|---|
| `runs` | Telling a session that its tool waits or has ended |
| `record` | Whether a question for the model is the one its turn is asking now, and going on when its answer arrives |

It asks the models only through `egress`.

## Where its attacks are tested

| Where | What it attacks |
|---|---|
| [`tests/attacks.rs`](../../services/conductor/src/agents/tests/attacks.rs) | A model or a tool that tries to approve, to write without an approval, or to act as someone else |
| [`tests/scripts/attacks.rs`](../../services/conductor/src/agents/tests/scripts/attacks.rs) | A script that calls what its agent cannot, or after it ended |
| [`tests/scripts/list_attacks.rs`](../../services/conductor/src/agents/tests/scripts/list_attacks.rs) | A list of writes that hides one, or sends one that nobody saw |
| [`tests/sessions.rs`](../../services/conductor/src/agents/tests/sessions.rs) | Reading or continuing someone else's session |
| [`tests/stream.rs`](../../services/conductor/src/agents/tests/stream.rs) | Following a session after signing out |
| [`tests/leases.rs`](../../services/conductor/src/agents/tests/leases.rs) | Two copies of conductor taking the same turn |
| [`tests/screens.rs`](../../services/conductor/src/agents/tests/screens.rs) | Reading someone else's screen |
