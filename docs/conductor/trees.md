# How does conductor say what a person is shown?

This is the module `trees`, in [`src/trees`](../../services/conductor/src/trees). An app draws its own screens. conductor tells it
**what** to show, as a tree: parts inside other parts, made only of data. No part can hold code.

| Tree | Who writes it | What it is for |
|---|---|---|
| An **approval** | conductor | Showing a write exactly as it would leave, so that a person can say yes or no |
| A **list** | conductor | Showing many writes at once, with one answer |
| A **screen** | The model of an agent | Answering with a table, a record or a component, and not only with text |

## How an approval is shown

Its tree is built from what the version declares and from the call itself. The model and the tool cannot change it.

| Part | What it says |
|---|---|
| `effect` | The tool, the system it calls, the address, and that it writes |
| `text` | The description that the builder wrote for the tool, if there is one |
| `fact` | One value that would be sent, exactly as it would leave. There is one part for each |
| `action` | An answer: `approve` or `reject` |

The app answers with the id of an action and the version of the tree. So conductor knows what the person saw.

A list is a part of kind `list`, with one `effect` for each write. It also says which list it is, of how many, and how many writes
there are in all. A list holds 50 writes at most, or 384 KiB. The rest go in the next one.

## How an agent's screen is read

1. The model calls the tool `show`, and writes the parts of the screen.
2. trees reads them into its own types. What it does not know is refused.
3. It writes two forms from them: a message in the format A2UI 1.0, for an app that draws it, and the same content as text.
4. The screen is kept, and sent to the app as an answer. The model is told that it was shown.

These are the parts that a model may use:

| Part | What it is |
|---|---|
| `text` | A paragraph |
| `value` | One datum with its label |
| `record` | Several values of one thing |
| `collection` | A table |
| `group` | Several of the others, under a title |
| A component | A piece of the builder's own app. The version declares its name and what data it takes |

If something is wrong, nothing is shown. The model is told where the problem is and why, so that it can try again. The person's app is told
that a screen was refused.

A small model does not always write the form it was asked for. If what it wrote can mean only one thing, trees reads it as that.
If it could mean two, it is refused. Nothing is guessed. For example, one part alone is read as a screen with that
part. And a record that ends with its only table is read as a group of two: the record, and the table below it.

| What is measured | Its limit |
|---|---|
| What the model writes | 128 KiB |
| Parts | 2,000 |
| A text or a value | 10,000 characters |
| A title or a label | 200 characters |
| The columns of a table | 64 |
| The levels of a component's data | 8 |

## Rules that always hold

- A tree holds data only: no code, no style and no address to go to. A builder's text with markup is shown as plain text.
- The values that an approval shows are the very text that will be sent.
- A tree is never changed once it was shown. Another version is another row.
- Only conductor writes the tree of an approval.
- A refused screen leaves no trace of its values, neither for the app nor in the answer to the model.

## Data

| Table | What a row is |
|---|---|
| `interface_tree` | What a person was shown: an approval, a list or a screen, with its version |

## Who it works with

It asks no other module.

| Who asks it | For what |
|---|---|
| `governance` | Making the tree of an approval or a list, keeping it and reading it |
| `agents` | Checking a screen, keeping it, and reading what was shown before |
| `runs` | The form of the tree, to tell a session what waits |
| `deploys` | The names that no component may take, and checking the schema of its data |

## Where its attacks are tested

| Where | What it attacks |
|---|---|
| [`domain/tests.rs`](../../services/conductor/src/trees/domain/tests.rs) | Text with markup, an answer that is not an action, and values that differ from what leaves |
| [`domain/screen/tests.rs`](../../services/conductor/src/trees/domain/screen/tests.rs) | A screen with code or an unknown part, and one past each limit |
| [`domain/screen/tests/one.rs`](../../services/conductor/src/trees/domain/screen/tests/one.rs) | A screen that could mean two things |
| [`adapters/data/tests.rs`](../../services/conductor/src/trees/adapters/data/tests.rs) | Data and schemas made to use too much time or memory |
| [`governance`'s `tests/approvals.rs`](../../services/conductor/src/governance/tests/approvals.rs) | An approval that does not show what will be sent |
