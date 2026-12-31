# How does an operator follow what happens?

This is the module `events`, in [`src/events`](../../services/conductor/src/events). It copies each entry of the record to a feed, without
its content. The operator of the engine reads that feed, for example to charge for the usage or to show it live.

## How an entry becomes an event

1. A module writes an entry in the record, and saves it.
2. The feed's writer notices at once. It also looks every second, in case it missed one.
3. It copies the new entries of each project, in order, and gives each one a **position** in the whole engine.

If several copies of conductor are running, only one writes the feed. If it stops, another takes its place within seconds.

Each event follows a public format, [CloudEvents](https://cloudevents.io). It says what happened, when, in which project, to which run
or version, and what it used. [Its schema](../../contracts/external/events.openapi.json) has every field.

## How the feed is read

| What the operator asks for | Its cursor |
|---|---|
| The events of all the projects it runs | `position` |
| The events of one project | `seq`, the number of the entry in that project's record |

A **cursor** says where to go on from: the last event that was read. Without one, the reading starts at the oldest event that is kept.

Both can be read in pages, of 100 events unless asked for up to 500, or as a stream that stays open. A stream that is cut goes on from
the last event it sent. Each operator may have 8 streams open on each copy of conductor.

## How long an event is kept

30 days, unless the engine is set to another time. The record keeps its entries longer.

If a cursor points to something that was already deleted, the answer is an error that says which is the oldest event left. So the
operator knows that it missed some, and never finds out later.

## Rules that always hold

- An event never has content or personal data: no message, no body of a call, no address that was called, no email.
- An operator reads the events of the projects it runs, and of no other.
- A later event always has a greater position. Whoever follows positions misses none.
- An entry is copied once.
- A failure of the feed never stops an action. The entries wait in the record.

## Data

| Table | What a row is |
|---|---|
| `event` | An event, with its position and the operator who may read it |
| `feed_head` | The last entry of each project that was copied, and the last one that was deleted |
| `feed_floor` | The last position that was deleted in the whole engine |

`event` is the only table that belongs to an operator and not to a project, so that an operator can read all its projects at once.

## Who it works with

| It asks | For what |
|---|---|
| `record` | The entries after the last one that was copied |
| `metering` | What each entry used |
| `runs` | The tool and the endpoint of each entry |
| `governance` | The approval of each step |
| `tenancy` | Which operator a project belongs to |

No other module asks it.

## Where its attacks are tested

| Where | What it attacks |
|---|---|
| [`tests/isolation.rs`](../../services/conductor/src/events/tests/isolation.rs) | Reading another operator's events, and finding content or personal data in one |
| [`tests/writers.rs`](../../services/conductor/src/events/tests/writers.rs) | Losing or disordering events when two write at once |
| [`tests/cursors.rs`](../../services/conductor/src/events/tests/cursors.rs) | Going on from an event that was already deleted |
| [`tests/streams.rs`](../../services/conductor/src/events/tests/streams.rs) | Repeating or skipping events when a stream is cut, and opening too many |
