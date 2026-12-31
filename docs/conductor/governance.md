# How does conductor decide what a project may do?

This is the module `governance`, in [`src/governance`](../../services/conductor/src/governance). It keeps two kinds of
permission:

| Permission | Who gives it | What it allows |
|---|---|---|
| **Grant** | A project admin, when a version adds or changes something | A tool may use one endpoint, which is one call of another system |
| **Approval** | The person who asked, each time | One write, with its exact content |

A tool that only reads needs a Grant for each endpoint it uses. One that writes also needs an approval for each write.

## How a version gets its Grants

1. A builder deploys a version. `deploys` finds what is new or different in what its tools use.
2. A project admin reads those changes, and signs in again to approve them.
3. The approval names the version and the hash of its manifest, the file that says what it declares. If a newer
   version arrived meanwhile, the approval is refused.
4. governance writes a Grant for each tool and each endpoint that the version uses.

A Grant applies only while the newest version declares that same use, with the same address, path and fields. If a
version changes it, the Grant stops applying until an admin approves the change.

### When a second person must agree

A project can turn on its **review setting**, so that nobody approves their own version. It needs at least two admins.

| Who wants to approve | What happens |
|---|---|
| The person who deployed the version | Refused |
| Another admin | The changes are approved |
| Any admin, when the deploy named no one | It counts as the first of two, and another admin must agree |
| That same admin, again | Refused |

## How a write is approved

1. A tool asks to write. governance opens an approval for that call, and `trees` keeps what the person will see: the
   system, the action and each value that would be sent.
2. The person who asked reads it and answers. To anyone else, it does not exist.
3. The answer names what they saw. If it names anything else, it is refused.
4. If they approve, the call may leave and its run is queued again. If they reject, nothing is sent and the run ends.

An approval waits 24 hours, unless the engine's operator set another time.

```mermaid
stateDiagram-v2
  [*] --> pending: a write waits
  pending --> approved: the person says yes
  pending --> rejected: the person says no
  pending --> expired: nobody answered in time
  pending --> cancelled: its run can no longer go on
```

## How many writes are approved at once

A script can ask for many writes together. The person answers them in lists, instead of one by one:

1. governance waits until every run that the script started together has ended or waits. Until then, nobody is shown
   anything, so a list never grows after someone saw it.
2. It puts the writes to the same endpoint in one list, 50 at most. The rest go in the next list.
3. The person may take some writes out, and answers for the whole list.
4. The approved writes leave one after another, in the order they were shown.

| The answer | What happens |
|---|---|
| Yes, saying which ones are out | The others leave |
| Yes, with every one out | The same as no |
| Yes, without saying which ones are out, not even none | Refused: that app may not have shown the whole list |
| No | Nothing of the list leaves, and the script ends |
| None in time | The same as no |

A no also cancels the lists that were not answered yet. What was approved in another list still leaves.

## How a Grant is taken back

1. An admin revokes the Grant. It needs no new sign-in, because stopping something should be fast.
2. From then on, no call that it allowed is recorded or sent.
3. The runs of that tool that were waiting or queued fail, and their approvals are cancelled.
4. The revocation is `pending` while a call that had already left may still be under way. Then it is `confirmed`.
   That takes 90 seconds at most, even if a call never gets an answer.

## Rules that always hold

- Whether a call reads or writes comes from the Grant, never from the tool or the model.
- Of several answers to an approval, exactly one counts.
- An approval holds for one write, with the values that were shown.
- An answer, what it does and its entry in the record are saved together, or none is.
- A call is recorded wholly before a revocation, or it is refused.
- Each refused attempt of a known person is recorded, up to five an hour for each person.

## Data

| Table | What a row is |
|---|---|
| `tool_grant` | A tool's permission to use one endpoint, who gave it, and who took it back |
| `approval` | A write that waits or waited, its exact content, who answered and when, and its list if it has one |
| `project_review` | Whether a project asks for a second person |
| `changes_review` | The first of the two approvals of a version whose deploy named no one |

## Who it works with

| It asks | For what |
|---|---|
| `deploys` | The newest version, and what its tools use |
| `trees` | Making, keeping and reading what a person was shown |
| `runs` | Letting an approved call go on, or ending its run |
| `identity` | Who the person of a request is, and whether their token still counts |
| `tenancy` | How many admins a project has |
| `credentials` | Where a revoked key stands, because one route answers about every revocation |
| `record` | Recording each approval, answer, expiry, refusal and revocation |

| Who asks it | For what |
|---|---|
| `runs` | Whether a tool may be used, and opening or cancelling an approval |
| `agents` | The form of a tool's name, and its answer when a tool has no Grant |
| `record` | Whether a Grant still applies just before a call leaves, and who approved it |
| `identity` | Performing an admin's approval, or a change of the review setting, after the new sign-in |
| `deploys` | What was already approved, and which approvals a version needs |
| `credentials` | Which tools a revoked key stops |
| `events` | Each approval, for the feed of events |

## Where its attacks are tested

| Where | What it attacks |
|---|---|
| [`tests/approvals.rs`](../../services/conductor/src/governance/tests/approvals.rs) | Answering someone else's approval, twice, too late, or for something that was not shown |
| [`tests/reviews.rs`](../../services/conductor/src/governance/tests/reviews.rs) | Approving one's own version, or turning the review off without a new sign-in |
| [`tests.rs`](../../services/conductor/src/governance/tests.rs) | Approving an old version, and using a permission after it was revoked |
| [`agents`'s `tests/scripts/list_attacks.rs`](../../services/conductor/src/agents/tests/scripts/list_attacks.rs) | Hiding a write in a list, or sending one that nobody saw |
