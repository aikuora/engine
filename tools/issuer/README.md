# issuer

The test issuer. It is an OIDC provider that stands in for the team issuer, which signs in the
builder's team for the projects it governs: it signs in, with no password, the person a sign-in's
`login_hint` names, or else a default one, as a test sets them, and its ID tokens for the engine
carry the role claim `aikuora_project_admin`, the projects that person governs. The engine
authenticates only with a client assertion signed by its own key. It can also be the provider a
project's apps sign their end users in at, so one person is both: each app is a client the control
port adds, with a secret, and gets the person's email and a refresh token when it asks for them. It
is test support for `conductor`'s team projects and
for whoever runs the platform against it. It is no unit and is never deployed outside the local run
and the tests: the root `Dockerfile` builds it as the target `issuer`, in a cargo build of its own
that no unit's image copies, and the local run (`deploy/local/compose.yaml`) starts it as the
service `issuer`, which `conductor` is configured with as its team issuer and `egress` reaches at
its name, and publishes its provider port on a port `deploy/local/run.sh` keeps, like Dex's, and its
control port, which `moon run local:ports` prints as `team-issuer` and `team-issuer-control`.

## How it works

```mermaid
flowchart LR
  test["a test"]
  browser["a browser"]
  egress["egress, for conductor"]
  app["an app's server"]
  control["control port: PUT /people/{subject}, PUT /clients/{id}, /ready"]
  provider["provider port: discovery, /keys, /authorize, /token"]
  people["People: each person's projects, email, whether disabled, codes, refresh tokens"]
  clients["Clients: each app's secret and redirect addresses"]
  test -- "sets a person, adds an app" --> control
  browser -- "a sign-in, by login_hint" --> provider
  egress -- "discovery, the key set, a code with the engine's assertion" --> provider
  app -- "discovery, a code or a refresh token with its secret" --> provider
  control --> people
  control --> clients
  provider --> people
  provider --> clients
```

The program listens on two ports, both plain HTTP: the provider port on `ISSUER_PROVIDER_ADDRESS`
(`0.0.0.0:8080` by default) and the control port on `ISSUER_CONTROL_ADDRESS` (`0.0.0.0:8081`). It is
the issuer `ISSUER_URL`, an http or https origin with no path, which its discovery document and ID
tokens name; the engine's client id there is `ISSUER_CLIENT_ID`, and the engine's public key is in
the file `ISSUER_ENGINE_KEY_FILE`, one line, the `SubjectPublicKeyInfo` of an Ed25519 key in base64,
as `tools/keys` writes `engine-public-key`. `ISSUER_DEFAULT_PERSON`, optional, is the subject signed
in when a request names no `login_hint`; they sign in from the start, with no project and no email
until the control port sets them. Unset or empty, such a request is refused. A missing or invalid
setting stops it before it listens. It prints the issuer and where it listens, then `ready`.

It makes one RSA 2048 key at each start, with rcgen, and never writes it, so a restart rotates it:
jsonwebtoken, which reads no PEM in this workspace, signs RS256 with a PKCS#1 key, which the issuer
reads out of rcgen's PKCS#8 one, its last element, an OCTET STRING. The key set holds that one key,
named by its RFC 7638 thumbprint.

- `GET /.well-known/openid-configuration` names the authorization endpoint `<issuer>/authorize`, the
  token endpoint `<issuer>/token` and the key set `<issuer>/keys`, the code flow and its refresh,
  the scopes `openid`, `email` and `offline_access`, RS256 ID tokens, S256 PKCE, and the client
  authentications: `private_key_jwt` with EdDSA, the engine's, and `client_secret_basic` and
  `client_secret_post`, the apps'.
- `GET /keys` answers the key set.
- `GET /authorize` takes the engine's client id with an http or https redirect address, or an app's
  with exactly one it registered, the code flow and an S256 PKCE challenge. It signs in the person
  `login_hint` names, or the default one without it, and sends the browser back to the redirect
  address with a code, for 60 seconds and one trade, and the request's `state`; someone unknown or
  disabled goes back with `error=access_denied`, a request without S256 with
  `error=invalid_request`, and an unknown client, a redirect address that is not one or one an app
  did not register goes nowhere, `400`. A person authenticates again, with a new `auth_time`, at
  their first sign-in and whenever a request has `prompt=login` or `max_age=0`.
- `POST /token` trades a code once, for the client and the redirect address it was given for and the
  verifier of its challenge. The engine authenticates only with its client assertion (RFC 7523):
  EdDSA, verified with the engine's public key, with the client id as `iss` and `sub`,
  `<issuer>/token` as `aud`, an expiry not past and at most 5 minutes off, and a `jti` it has not
  taken before. An app authenticates only with its secret, by HTTP Basic, the id and the secret each
  form-encoded, or in the form as `client_id` and `client_secret`. Anything else, or two methods at
  once, is `401` `invalid_client`; a code that is spent, expired or traded by another client or with
  another address or verifier, or whose person is disabled since, is `400` `invalid_grant`. It
  answers an opaque access token and an ID token, RS256 with its key's id, with `iss`, `sub`, the
  client id as `aud` and `azp`, the sign-in's `nonce`, `auth_time`, `iat` and `exp` 5 minutes later.
  The engine's also has `aikuora_project_admin`, the person's projects, and never comes with a
  refresh token. An app's never has that claim: it has `email` and `email_verified`, `true`, when
  the app asked for the scope `email` and the person has one, and comes with a refresh token when it
  asked for `offline_access`.
- `POST /token` with `grant_type=refresh_token` gives an app a new ID token of the same sign-in,
  with the person's email as it is then and no `nonce`. The refresh token stays the same, works only
  for the client it was given to, and ends for good once its person is disabled or the issuer
  restarts: `400` `invalid_grant`.

## Control interface

- `PUT /people/{subject}` with `{"projects": [...], "email"?, "disabled"?}` sets the person: the
  projects their role claim names, at most 1,024, past the 256 `conductor` reads, their email, of 1
  to 320 characters, none when absent, and whether they are disabled, `false` when absent; `204`. A
  subject of 1 to 255 characters, `400` otherwise; a body with any other member, or more projects,
  `422`, naming what is wrong. A disabled person is signed in no more, and a code or a refresh token
  given before trades for nothing.
- `PUT /clients/{id}` with `{"secret", "redirect_uris": [...]}` adds an app's client, or replaces
  it: a secret of 1 to 255 characters, and 1 to 32 http or https addresses with no fragment; `204`.
  An id of 1 to 255 printable ASCII characters without whitespace, `400` otherwise; the engine's own
  id is `409`; any other body is `422`, naming what is wrong. It keeps only a tag of the secret, and
  compares secrets in constant time.
- `GET /ready` answers `200 ready`.

## Use

In the local run, set a person on the control port `sh deploy/local/run.sh ports` prints as
`team-issuer-control`, then sign them in to a team project through `conductor`'s `authorize`, with
their subject as `login_hint`:

```sh
control=$(sh deploy/local/run.sh ports | sed -n 's/^team-issuer-control=//p')
curl -X PUT "http://127.0.0.1:$control/people/ada" \
  -H 'content-type: application/json' -d '{"projects": ["<project id>"]}'
```

Add an app there too, and it signs people in at the issuer `team-issuer` names:

```sh
curl -X PUT "http://127.0.0.1:$control/clients/my-app" -H 'content-type: application/json' \
  -d '{"secret": "<secret>", "redirect_uris": ["http://localhost:5173/callback"]}'
```
