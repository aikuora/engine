# How does conductor know who a person is?

This is the module `identity`, in [`src/identity`](../../services/conductor/src/identity). It signs people in, gives
them tokens, and checks those tokens at each request. It knows two kinds of person:

| Person | What they do | The token they show | How long it lasts |
|---|---|---|---|
| **End user** | Uses an app of the project | A **platform token** | 15 minutes by default, 1 hour at most |
| **Project admin** | Governs the project, through a program that the engine's installer registered (a **governance client**) | A **governance token** | The same |

conductor keeps no password. A sign-in provider that the project trusts says who the person is, in a signed **ID token**.

## How an end user gets a token

The app signs its user in by itself, and then trades that sign-in for a platform token:

1. The app sends the user's ID token, with its own id and secret.
2. identity asks `egress` for the provider's public keys, and checks the ID token with them.
3. It finds the person by provider and subject, the id that the provider gives them. If they are new, it adds them.
4. It answers a platform token, which names the person, the app and the project. conductor keeps no copy.

```mermaid
sequenceDiagram
  participant A as the app
  participant I as identity
  participant T as tenancy
  participant E as egress
  A->>I: trade this ID token, with the app's secret
  I->>T: is it an app of the project?
  I->>E: what are the provider's keys?
  I->>I: check the signature, the provider, the app and the time
  I->>I: find or add the person
  I-->>A: a platform token
```

The ID token must be signed with RS256, come from the app's own provider, be made for that app and be current. One
minute of difference between clocks is accepted. Every ID token that is refused gets the same answer, so
it teaches an attacker nothing.

A platform token never lasts longer than the ID token it was traded for.

The app signs the person out by revoking any of their tokens. That stops every token they had until then, in every app.
There is no token to renew one: the app trades a new ID token.

## How a project admin signs in

1. The governance client sends the person's browser to conductor, and says where it should come back.
2. conductor sends the browser on to the provider, with a cookie that marks this sign-in.
3. The provider sends the browser back. Only the browser that has that cookie can finish the sign-in.
4. `egress` trades the provider's code for the person's ID token, and identity checks it.
5. If the person is an admin of the project, the browser returns to the client with a **one-time code**.
6. The client trades the code for a governance token, once, within 60 seconds.

```mermaid
sequenceDiagram
  participant B as the person's browser
  participant I as identity
  participant P as the sign-in provider
  participant E as egress
  participant T as tenancy
  participant C as the governance client
  C->>B: go and sign in
  B->>I: start a sign-in for this client
  I-->>B: a cookie, and go to the provider
  B->>P: sign in
  P-->>B: go back to conductor, with a code
  B->>I: the cookie and the code
  I->>E: trade the code for the ID token
  I->>I: check the ID token
  I->>T: are they an admin?
  I-->>B: go back to the client, with a one-time code
  B->>C: the one-time code
  C->>I: trade it for a governance token
```

| How the sign-in ends | Where the browser goes |
|---|---|
| The person is an admin, or redeems an invitation | To the client, with the code |
| The person is not an admin | To the client, with the reason. It is recorded, at most 5 times an hour for each person, unless the sign-in was for an act. After that, the reason is `limited` |
| No sign-in of this browser waits for that answer | Nowhere |

A provider that `egress` trusts only for its public keys can identify an app's end users, but no admin signs in through it.

In a team project, the admin signs in at the engine's team issuer. There conductor shows no secret: it proves who it is with a
statement signed by the engine's own key. The ID token must then name this project among those the person governs.

## How an important act asks for a new sign-in

A stolen token must not be enough to change what a project may do. So these are **acts**: asked first, then performed after a
new sign-in.

| Act | What it is about | The module that performs it |
|---|---|---|
| Approve a version's changes | The version, and the hash of what it declares | `governance` |
| Turn the review of versions on or off | The new value | `governance` |
| Enter a key | The other system, or the model provider | `credentials` |
| Revoke a key | The same | `credentials` |
| Add an app | Its provider and its id there | `tenancy` |
| Remove an app | The same | `tenancy` |

1. The client asks for the act.
2. The person signs in again at their own provider, even if they had just signed in.
3. The client performs the act with the code of that sign-in, within 5 minutes.

An act is performed once. If its effect is refused, the act is still there to try again.

Revoking a Grant is not an act. It only takes a permission away, so it should be fast.

## How each request is checked

| | A platform token | A governance token |
|---|---|---|
| **What it opens** | The platform API of one project | The governance API of one project |
| **Signature** | By one of conductor's keys | By one of conductor's keys |
| **What must still be true** | It has not expired, the person has not signed out, and the app is still listed | It has not expired or been signed out, the client is still registered, and the person is still an admin |
| **A cookie sent with it** | Ignored | The request is refused |

A browser may call the governance API from another site only if that site is one that a registered client lists. No other
API allows it.

## Rules that always hold

- A person is a provider and a subject together. The same subject at two providers is two people.
- A token opens one project and one kind of API.
- A token is checked at every request, with the database's clock.
- A sign-out happens wholly before or wholly after a request, never in the middle.
- A sign-in, a one-time code and an act are used once.
- A person who is refused is not added to the project's people.
- No token and no answer of a provider is kept.
- Two requests to perform one act never both do it.

## Data

| Table | What a row is |
|---|---|
| `person` | A person of a project, by provider and subject, and the time before which their tokens no longer count |
| `sign_in` | A sign-in of a governance client, for 10 minutes, and its one-time code. The cookie's value and the one-time code are kept only as hashes |
| `governance_token` | Whom a governance token names, through which client, and when it ends. Never the token |
| `act` | An act that was asked, what it is about, who asked and whether it was performed |

## Who it works with

| It asks | For what |
|---|---|
| `tenancy` | Which providers and apps a project trusts, who its admins are, and performing the acts on apps |
| `governance` | Performing the approval of a version and the change of the review setting |
| `credentials` | Performing the entry or revocation of a key |
| `record` | Recording a redeemed invitation, an app added or removed, and a refused sign-in |

| Who asks it | For what |
|---|---|
| `agents` | Who the end user of a request is, and whether their token still counts |
| `runs` | The same |
| `governance` | The same, and who the admin of a request is |
| `credentials` | Who the admin of a request is |
| `deploys` | Who the admin of a request is, and who approved each version |
| `tenancy` | Who the admin of a request is, and finding or adding the person that a deploy credential names |
| `record` | Whether a person's token still counts, before it records that they were refused |

It reaches the sign-in providers only through `egress`.

## Where its attacks are tested

| Where | What it attacks |
|---|---|
| [`tests/sign_in.rs`](../../services/conductor/src/identity/tests/sign_in.rs) | Finishing someone else's sign-in, an old one, or one twice |
| [`tests/tokens.rs`](../../services/conductor/src/identity/tests/tokens.rs) | A provider's ID token that is forged, expired or meant for someone else |
| [`tests/exchange.rs`](../../services/conductor/src/identity/tests/exchange.rs) | Trading an ID token that should not be traded |
| [`tests/end_users.rs`](../../services/conductor/src/identity/tests/end_users.rs) | A platform token that is altered, expired, of another project or of someone who signed out |
| [`tests/clients.rs`](../../services/conductor/src/identity/tests/clients.rs) | Taking another client's code, and using a governance token where it does not count |
| [`tests/acts.rs`](../../services/conductor/src/identity/tests/acts.rs), [`tests/client_acts.rs`](../../services/conductor/src/identity/tests/client_acts.rs) | Performing an act twice, too late, without its sign-in or as someone else |
| [`tests/apps.rs`](../../services/conductor/src/identity/tests/apps.rs) | Using a token after its app was removed |
| [`tests/team.rs`](../../services/conductor/src/identity/tests/team.rs), [`tests/team_tokens.rs`](../../services/conductor/src/identity/tests/team_tokens.rs), [`tests/team_apps.rs`](../../services/conductor/src/identity/tests/team_apps.rs) | Governing a team project without being named for it |
| [`tests/cross_origin.rs`](../../services/conductor/src/identity/tests/cross_origin.rs) | Calling the governance API from another site |
