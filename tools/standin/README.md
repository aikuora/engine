# standin

The stand-in system. It stands in for the external system of any connector, so a tool that writes
can be tried before a real system is behind its connector: it accepts any path, keeps what it is
sent in memory and answers it back. It is no unit and serves only a run on one machine: the root
`Dockerfile` builds it as the target `standin`, in a cargo build of its own that no unit's image
copies.

## How it works

```mermaid
flowchart LR
  egress["egress, for any connector"]
  person["a test, or whoever runs the platform"]
  system["system: the provider port, any path"]
  control["control: the control port, /received, /ready"]
  store["store: the items held and the requests received"]
  egress -- "a call's method, path and body" --> system
  person -- "what was received?" --> control
  system -- "keeps, reads, changes" --> store
  control -- "reads" --> store
```

The program listens on two ports, both plain HTTP: the provider port on `STANDIN_PROVIDER_ADDRESS`
(`0.0.0.0:8080` by default) and the control port on `STANDIN_CONTROL_ADDRESS` (`0.0.0.0:8081`). It
prints `listening provider=<address> control=<address>`, then `ready`.

Every connector has the same base URL, with no path:
`AIKUORA_EGRESS_CONNECTORS={"crm": "http://standin:8080", "billing": "http://standin:8080"}`. The
path is the call's own, so **calls of different connectors are not told apart**: two connectors that
use the same path share its items, and `GET /received` does not say which one a request came from.

**system** takes a request's method, path and body and never reads its headers, so the credential a
call carries is never kept or shown. A real system may refuse what it accepts: it checks no
credential, no field and no path.

| Request | Answer |
|---|---|
| `POST <path>` | `201` with the JSON object it was sent plus an `id`, a number of its own that replaces any `id` sent; no body is an object with no fields. |
| `GET <path>` | The items posted to that path, as a list, oldest first; `[]` when there are none. |
| `GET <path>/<id>` | That item. |
| `PUT <path>/<id>` | The item with the fields sent in place of all it had but its `id`. |
| `PATCH <path>/<id>` | The item with each field sent set, and its others as they were. |
| `DELETE <path>/<id>` | The item it removed. |

An item it does not hold is `404`: any path that ends in a number, or that is below a list with
items, and is neither an item nor a list. A body that is not a JSON object is `400`, and any other
method `405`. An error's body is `{"error": "<why>"}`. A query changes nothing in the answer.

**store** holds both, in memory, until the program stops. A body, and an item with all its changes,
is at most 64 KiB (`413`, and a body over it is not kept as received). It keeps the last 1,000 items
and the last 1,000 requests; the oldest leaves first.

## Control interface

- `GET /received` gives the requests the provider port received, in order, refused ones too, each
  `{"method", "path", "body"}`: the path with its query, and the body as JSON, as text when it is
  not JSON, or `null` when there was none.
- `GET /ready` answers `200 ready`.

## Contracts

None of its own. It answers whatever a connector's endpoints call, and its control interface is the
one above.

## Use

```sh
cargo run -p standin &
curl -X POST http://127.0.0.1:8080/records -d '{"text": "my first record"}'
curl http://127.0.0.1:8080/records
curl http://127.0.0.1:8081/received
```
