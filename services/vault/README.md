# vault

vault keeps each project's credentials encrypted, and hands `egress` the one credential a call needs.
No tool, app or model ever holds a credential.

It serves three flows:

- **The governed write:** `egress` sends a call, or asks a model, with the project's credential.
- **The deploy:** an operator makes a project with the client secret of each sign-in provider it
  trusts, and that secret later completes its people's sign-ins.
- **The credential's entry:** a project admin enters the key of a connector (the external system a
  tool calls) or of a model provider, and revokes it.

## How it works

1. `conductor` asks vault for the project's public key. It passes the key to whoever holds the secret.
2. That side seals the secret: it encrypts it with the public key, so that only vault can open it.
   `conductor` passes the sealed bytes on and cannot read them.
3. vault opens them once, to prove they were sealed for that project and that use. Then it drops what
   they hold and keeps only the sealed bytes.
4. When a call needs the secret, `egress` presents a request that `conductor` signed for that call.
   vault marks the request as used, opens the secret and answers with it.

Each project has a key pair of its own. The private key is stored encrypted ("wrapped") by a master key.
The master key never leaves OpenBao, the key service, which wraps and unwraps for vault.

```mermaid
flowchart LR
  conductor["conductor: stores and deletes"]
  egress["egress: opens"]
  subgraph vault
    callers["callers: who is asking"]
    credentials["credentials: the sealed secrets"]
    keys["keys: one key pair per project"]
  end
  postgres[("PostgreSQL")]
  openbao["OpenBao: the master key"]
  conductor -- "asks for a public key" --> keys
  conductor -- "a sealed credential" --> credentials
  egress -- "a signed request" --> credentials
  keys -- "a service key to check" --> callers
  credentials -- "a service key to check" --> callers
  callers -- "a service key to hash" --> postgres
  credentials -- "sealed bytes to open" --> keys
  credentials -- "sealed credentials and what was used" --> postgres
  keys -- "key pairs" --> postgres
  keys -- "a private key to wrap or unwrap" --> openbao
```

A service key is the secret a unit proves itself with, sent as `Authorization: Bearer`. Every route
first asks `callers` whether the key is the one of the caller it answers, and refuses the request if
it is not.

| Module | What it is responsible for | Tables it owns |
|---|---|---|
| `callers` | Knows `conductor` and `egress` by the hashes of their service keys, and says whether a request comes from the one its route answers | None |
| `keys` | Makes a project's key pair the first time it is asked for, and opens what was sealed with it | `project_key` |
| `credentials` | Stores, deletes and opens sealed credentials | `sealed_credential`, `spent_ticket`, `spent_request` |

## Rules that always hold

- A sealed credential opens only for the project, the purpose and the name it was sealed for. A model
  provider's key also opens only for that provider's kind, such as `openai`.
- A name holds one credential for each purpose. Storing another replaces it.
- Each sealed credential carries a ticket, an id that is used once. So the same sealed bytes are never
  accepted twice, even after the credential is deleted.
- A signed request opens at most one credential, once. If it finds none or the opening fails, it stays
  used.
- Which credential opens is named only by the signed request, and never by who presents it.
- A private key is unwrapped for one opening and is never kept in clear.
- Printing a credential or a private key for debugging shows `hidden`, never its value.

## API

Each route answers only one caller.

| Route | Caller | What it does |
|---|---|---|
| `GET /v1/projects/{project}/key` | `conductor` | Gives the project's public key |
| `PUT /v1/projects/{project}/credentials/{purpose}/{name}` | `conductor` | Stores one sealed credential, of at most 4 KiB |
| `DELETE /v1/projects/{project}/credentials/{purpose}/{name}` | `conductor` | Deletes it |
| `POST /v1/credentials` | `egress` | Takes only a signed request, and gives the credential it names |

`{purpose}` says what a credential is for, and `{name}` which one it is:

| Purpose | Name |
|---|---|
| `connector` | The connector's name |
| `oidc-client` | The address of the sign-in provider (its OIDC issuer) |
| `model` | The model provider's name in the project |

| Contract | What vault does with it |
|---|---|
| [Credential API](../../contracts/internal/credential.openapi.json) | Serves it. It has every status and body |
| [Sealed credential](../../contracts/external/sealed.schema.json) | Owns it: it publishes the format, and reads it when it stores one |
| [Signed request](../../contracts/internal/signed-request.openapi.json) | Checks it before it opens a credential |

## Data

vault has a PostgreSQL database of its own. Row-level security, PostgreSQL's filter on the rows a role
may see, confines every table to one project at a time. [`database/roles.sql`](database/roles.sql) shows
the database and its two roles, as the local environment and the tests make them.

```mermaid
erDiagram
  project_key ||--o{ sealed_credential : "seals"
  project_key {
    uuid project_id PK
    uuid key_id
    bytea public_key
    text wrapped_private_key
    timestamptz created_at
  }
  sealed_credential {
    uuid project_id PK
    text purpose PK
    text name PK
    text kind "only for a model provider's key"
    uuid key_id FK
    uuid ticket
    bytea enc
    bytea ciphertext
    timestamptz stored_at
  }
  spent_ticket {
    uuid project_id PK
    uuid ticket PK
    timestamptz spent_at
  }
  spent_request {
    uuid project_id PK
    uuid jti PK
    timestamptz expires_at
  }
```

| Table | What a row is |
|---|---|
| `project_key` | A project's key pair |
| `sealed_credential` | A credential, as its sealed bytes |
| `spent_ticket` | The ticket of a credential that was once stored |
| `spent_request` | A signed request that was used, kept while it could still be accepted |

## Configuration

`vault serve`, the default command, runs the API. `vault migrate` updates the database. Each one refuses to
start when a setting it needs is missing or invalid. When `vault serve` is told to stop, by a SIGTERM, the requests
under way get their answers within the limit [`link`](../../crates/link/README.md) sets.

| Variable | What it holds |
|---|---|
| `AIKUORA_VAULT_ADDRESS` | Where it listens; `0.0.0.0:8080` by default |
| `AIKUORA_VAULT_DATABASE_URL` | PostgreSQL, as the role that owns nothing and cannot bypass row-level security |
| `AIKUORA_VAULT_MIGRATION_DATABASE_URL` | PostgreSQL, as the role that owns the tables; only for `vault migrate` |
| `AIKUORA_VAULT_OPENBAO_URL` | OpenBao's address |
| `AIKUORA_VAULT_OPENBAO_TOKEN_FILE` | The file with OpenBao's token |
| `AIKUORA_VAULT_CONDUCTOR_KEY_FILE` | The file with `conductor`'s service key |
| `AIKUORA_VAULT_EGRESS_KEY_FILE` | The file with `egress`'s service key, which must be a different one |
| `AIKUORA_VAULT_REQUEST_KEYS_FILE` | The file with the one or two public keys that check `conductor`'s signed requests |
| `AIKUORA_VAULT_TLS_CERT_FILE` | The file with vault's own certificate |
| `AIKUORA_VAULT_TLS_KEY_FILE` | The file with that certificate's private key |
| `AIKUORA_VAULT_CA_FILE` | The file with the only authority vault trusts for OpenBao |

vault serves over TLS 1.3. It also reaches PostgreSQL and OpenBao only over TLS, and checks their
certificates. So it refuses an address without these, unless the address is on its own machine:

| Address | What it needs |
|---|---|
| PostgreSQL, both of them | `sslmode=verify-full`, and `sslrootcert` with the file of the authority to trust |
| OpenBao | `https` |

## Security

The whole unit is one sensitive zone, credentials. Its attacks are listed in `security/credentials.md`, in
the system's direction repository, with the test of each one that has it. These tests attack vault itself:

| Where | What it attacks |
|---|---|
| [`src/api/tests.rs`](src/api/tests.rs) | Each route with another caller's key, or with none |
| [`src/api/tests/attacks.rs`](src/api/tests/attacks.rs) | Storing a credential that is altered, replayed, too large, in clear or sealed for another use |
| [`src/api/tests/model_keys.rs`](src/api/tests/model_keys.rs) | Model providers' keys, and one purpose passed off as another |
| [`src/api/tests/requests.rs`](src/api/tests/requests.rs) | Opening with a request that is not signed, expired, used or for another project |
| [`src/keys/tests.rs`](src/keys/tests.rs) | Taking the master key out of OpenBao |

Others attack what vault shares with the other units:

| Where | What it attacks |
|---|---|
| [`protocol`'s signing tests](../../crates/protocol/src/signing/tests.rs) | The signature of a request |
| [`link`'s TLS tests](../../crates/link/src/tls_tests.rs) | The connections between units |
| [The end-to-end test](../conductor/tests/e2e/flows.test.ts) | The running engine: its networks, its logs and its stored data |

## Use cases

Each one starts with the same step, which the diagrams leave out: the route asks `callers` to check the
service key.

Giving a project's public key:

```mermaid
sequenceDiagram
  participant C as conductor
  participant K as keys
  participant D as PostgreSQL
  participant B as OpenBao
  C->>K: GET the project's key
  K->>D: does it have a key pair?
  opt it has none
    K->>K: make one
    K->>B: wrap its private key
    K->>D: keep the pair
  end
  K-->>C: 200 with the public key
```

Storing a credential:

```mermaid
sequenceDiagram
  participant C as conductor
  participant V as credentials
  participant K as keys
  participant B as OpenBao
  participant D as PostgreSQL
  C->>V: PUT a sealed credential
  V->>V: check its size and format
  V->>D: was its ticket used?
  V->>K: open it, for this project and use
  K->>D: read the project's key pair
  K->>B: unwrap its private key
  K-->>V: it opens
  V->>D: mark the ticket used, keep the sealed bytes
  V-->>C: 201 when new, 204 when it replaced one
```

Opening a credential:

```mermaid
sequenceDiagram
  participant E as egress
  participant V as credentials
  participant K as keys
  participant B as OpenBao
  participant D as PostgreSQL
  E->>V: POST a request signed by conductor
  V->>V: check its signature and its time
  V->>D: mark the request used, read the sealed bytes
  V->>K: open them
  K->>D: read the project's key pair
  K->>B: unwrap its private key
  K-->>V: the credential
  V-->>E: 200 with the credential
```
