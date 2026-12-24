# keys

Makes an installation's keys once: the service key of each pair of units that call each other, the
Ed25519 key `conductor` signs platform tokens with, and the installation's trust: its authority, a
certificate for each server's name that authority signed, the Ed25519 key `conductor` signs its
requests to the other units with, and the engine's own Ed25519 key, which signs its client
assertions at the team issuer. It is no unit, and serves only runs on one machine: the root
`Dockerfile` builds it as the target `keys`, in a cargo build of its own that no unit's image
copies. The local run (`deploy/local/run.sh up`) runs it as this machine's user into
`target/local/<project>/`, and `deploy/dev/compose.yaml` has it as the service `keys`, which writes
into the folder `AIKUORA_SECRETS_DIR` as the user `AIKUORA_KEYS_USER`; Compose hands the units the
files as secrets.

## How it works

```mermaid
flowchart LR
  run["run.sh up, or docker compose run keys"]
  keys["keys <folder>"]
  folder["the folder: service keys, token keys, and keys/ with the trust"]
  units["the units, through Compose's secrets"]
  run --> keys
  keys -- "writes each key it does not hold" --> folder
  folder --> units
```

`keys <folder>` makes only what the folder lacks and never replaces a key it holds, so an
installation keeps its keys across starts; removing the folder makes new ones at the next. A
missing or empty service key or `token-keys` is made alone. The trust, in the folder's `keys/`, is
made whole: nothing is written there when it holds `ca.pem` and `engine-key`, and one that holds
`ca.pem` alone, made before the engine had its own key, gets that key and nothing else. Otherwise
it makes the
authority, an ECDSA P-256 key that lives only in memory, so its private key is never written and,
once the servers' certificates are signed, it can sign no other, with a certificate valid for ten
years from today that may sign server certificates only. For each of `conductor`, `egress`,
`vault`, `postgres` and `openbao` it makes a new ECDSA P-256 key and a certificate for that one DNS
name, for server authentication, valid as long as the authority. It makes `conductor`'s request
key and the engine's own key, two Ed25519 keys, in the same PKCS#8 v1 form as the keys of platform
tokens, each public half before its private one. It writes the authority's certificate last, so a run stopped half-way leaves no `ca.pem` and the next one makes a
whole new set. Every file is readable by all on this machine (`0644`), since each unit's own user
reads it through a bind mount, in a folder only one Compose project uses:

| File | What it holds |
| --- | --- |
| `conductor-key`, `egress-key` | The service keys of `conductor` and of `egress` to `vault`: 32 random bytes each, in hexadecimal, as every service key |
| `record-key` | `egress`'s service key to `conductor`'s record |
| `outbound-key` | `conductor`'s service key to `egress`'s outbound requests |
| `sandbox-key` | `sandbox`'s service key to `conductor`'s work API, the root of every project's own key |
| `token-keys` | The key `conductor` signs platform tokens with: one line, its private key in PKCS#8 v1, in base64, the form of `AIKUORA_CONDUCTOR_TOKEN_KEYS_FILE` |
| `keys/ca.pem` | The authority's certificate, in PEM: what every client of another unit trusts, alone |
| `keys/<server>.pem` | The certificate of `<server>`, in PEM |
| `keys/<server>.key` | Its private key, in PKCS#8 PEM |
| `keys/request-keys` | `conductor`'s request key: one line, its private key in PKCS#8 v1, in base64, the form of `AIKUORA_CONDUCTOR_TOKEN_KEYS_FILE` |
| `keys/request-public-keys` | One line: its public key's `SubjectPublicKeyInfo` (RFC 8410), in base64 |
| `keys/engine-key` | The engine's own key, apart from the token keys and never rotated with them: one line, its private key in PKCS#8 v1, in base64, the form of `AIKUORA_CONDUCTOR_ENGINE_KEY_FILE` |
| `keys/engine-public-key` | One line: its public key's `SubjectPublicKeyInfo` (RFC 8410), in base64, which the local run hands the test issuer |

The library gives the same pieces to tests, which make throwaway authorities and certificates as
an installation's are: `Authority::new`, `Authority::issue(name)` (an `Issued` certificate and key),
`Authority::pem`, `ed25519_key` and `write`.

## Contracts

None.
