# How does conductor know a project and who may govern it?

This is the module `tenancy`, in [`src/tenancy`](../../services/conductor/src/tenancy). It keeps each project,
and the people and programs that the project trusts:

| Who or what | What it is |
|---|---|
| **Operator** | Whoever runs the engine. It makes the projects, and proves itself with the operator's credential |
| **Sign-in provider** | A service that says who a person is, such as Google. Each project names the ones it trusts |
| **Project admin** | A person who approves what a project may do and enters its keys |
| **App** | A program that end users reach the project through |
| **Deploy credential** | What a builder shows to upload a version |

## How a project is made

1. The operator asks for a project, and names the sign-in providers it trusts.
2. tenancy makes the project and an **invitation** for its first project admin. The invitation is shown once.
3. For each provider, the operator stores the secret that conductor will use there (its client secret).
4. The first admin signs in with the invitation, which is then used up.

A provider's address starts with `https://`. On an engine that sets `LOCAL_ISSUERS`, one on `http://localhost` is
accepted too.

## How a provider's secret is stored

conductor never sees the secret. The operator's own tool seals it, so that only `vault` can open it.

1. The operator asks to seal it. tenancy answers with the project's public key and a **ticket**, an id that is used once.
2. The operator's tool seals the secret with both, and sends it.
3. tenancy checks the ticket and passes the sealed bytes to `vault`.
4. When `vault` stored them, tenancy marks the secret as stored. The ticket is spent even if `vault` refused it.

A stored secret is never replaced. Otherwise the operator could change it and lock the project's admins out.

```mermaid
sequenceDiagram
  participant O as the operator's tool
  participant T as tenancy
  participant V as vault
  O->>T: I want to seal a provider's secret
  T->>V: what is the project's public key?
  T-->>O: the key and a new ticket
  O->>O: seal the secret
  O->>T: the sealed secret
  T->>T: is it this ticket, with nothing stored yet?
  T->>V: store it, unopened
  T->>T: spend the ticket, and mark the secret stored
  T-->>O: stored
```

## How a person becomes a project admin

There are two kinds of project. Which one it is, is decided when it is made and never changes.

| | A project with an invitation | A team project |
|---|---|---|
| **Who governs it** | Whoever redeems the invitation | The builder's team |
| **Where its admins sign in** | At a provider the project trusts | At the engine's team issuer, the sign-in provider of the team |
| **What names an admin** | The invitation, once | The team issuer, at every sign-in |
| **How someone stops being one** | They do not: the row is never removed | Their next sign-in no longer names the project |
| **Providers it trusts** | 1 to 8 | 0 to 8, only for its apps' end users |

A team project can be made only on an engine that has a team issuer.

## How an app is added and removed

A project admin adds and removes an app, and signs in again first.

- An app is known by its provider and its id there. Only one project of the engine may list it.
- Its secret is shown once.
- conductor's own id at a provider cannot be added as an app.
- Removing an app stops every token that was given through it. Adding it again does not bring them back.

## How a deploy credential works

The operator makes one for a project. It lasts an hour and deploys only that project. It names the person it deploys for,
or no one, as when a CI deploys. That person must come from a provider that the
project trusts. In a team project, they may also come from the team issuer.

## Rules that always hold

- Another operator's project is answered as if it did not exist.
- A credential, an invitation and an app's secret are random. Only their hash is kept, so none can be shown again.
- A redeemed invitation names one admin, once.
- conductor can add a project admin of an invitation, but never change or remove one.
- What an operator makes and its entry in the record are saved together.
- An app is removed wholly before or wholly after a token of it is checked, never in between.

## Data

| Table | What a row is |
|---|---|
| `operator_credential` | The hash of an operator's credential. No project can read it |
| `project` | A project: its name, who made it, and whether the team governs it |
| `trusted_provider` | A sign-in provider the project trusts, conductor's id there, the ticket and whether the secret is stored |
| `app_client` | An app: its provider, its id there, the hash of its secret, who added it and when |
| `invitation` | The hash of a project's invitation |
| `project_admin` | The person who redeemed an invitation |
| `claimed_admin` | An admin of a team project, and when the team issuer last said so |
| `deploy_credential` | The hash of a deploy credential, when it expires and whom it deploys for |

## Who it works with

| It asks | For what |
|---|---|
| `identity` | Finding or adding the person a deploy credential names, and checking an admin's token when they read the apps |
| `record` | Recording a project or a deploy credential that was made |

| Who asks it | For what |
|---|---|
| `identity` | Which providers, apps and admins the project has, redeeming an invitation, and adding or removing an app |
| `deploys` | Whether a deploy credential is valid, and how many admins the project has or invited |
| `governance` | How many admins the project has, before it can ask for two |
| `agents` | Whether a project belongs to the operator who asks for a trace |
| `metering` | Whether a project belongs to the operator who asks for its usage |
| `events` | Which projects an operator runs |

It also asks `vault` for the project's public key, and gives it the sealed secrets to store.

## Where its attacks are tested

| Where | What it attacks |
|---|---|
| [`tests.rs`](../../services/conductor/src/tenancy/tests.rs) | Reading another operator's project, and trusting a local provider where it is not allowed |
| [`tests/providers.rs`](../../services/conductor/src/tenancy/tests/providers.rs) | Replacing a stored secret, using a ticket twice, and changing a project's providers or admins |
| [`tests/deployers.rs`](../../services/conductor/src/tenancy/tests/deployers.rs) | Deploying for a person the project does not trust, or with an expired credential |
| [`tests/team.rs`](../../services/conductor/src/tenancy/tests/team.rs) | Making a team project on an engine without a team issuer |
| [`identity`'s `tests/apps.rs`](../../services/conductor/src/identity/tests/apps.rs) | Using a token of a removed app, and removing one while it is in use |
