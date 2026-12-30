# model

The test model provider. It answers as Anthropic's Messages API and OpenAI's Responses API, the
way rig 0.47.2 reads them, with what each test scripts, or by fixed rules when nothing is, and keeps
every request it receives. It is test support for `egress` and for whoever runs the platform against
it. It is no unit and is never deployed outside the local run and the tests: the root `Dockerfile`
builds it as the target `model`, in a cargo build of its own that no unit's image copies, and the
local run (`deploy/local/compose.yaml`) starts it as the service `model`, which `egress` sends every
model call to, and publishes its control port, which `moon run local:ports` prints as `model`.

## How it works

```mermaid
flowchart LR
  test["a test"]
  egress["egress, through rig"]
  control["control port: /script, /release, /requests, /ready"]
  provider["provider port: /v1/messages, .../responses"]
  models["Models: each model's answers, requests and held answers"]
  unscripted["unscripted: the answer by fixed rules, over the tools listed"]
  test -- "scripts, releases, reads" --> control
  egress -- "a model call, as each kind" --> provider
  control --> models
  provider --> models
  provider -- "a request with nothing scripted" --> unscripted
```

The program listens on two ports, both plain HTTP: the provider port on `MODEL_PROVIDER_ADDRESS`
(`0.0.0.0:8080` by default) and the control port on `MODEL_CONTROL_ADDRESS` (`0.0.0.0:8081`). It
prints `listening provider=<address> control=<address>`, then `ready`. Point `egress` at it with
`AIKUORA_EGRESS_MODEL_PROVIDERS={"anthropic": "http://<host>:8080", "openai": "http://<host>:8080/v1"}`.
A test in the same process calls `start`, which serves both on free ports of the loopback and
gives their addresses and the `Models` it keeps.

The provider port writes HTTP/1.1 by hand, one request per connection, so an answer can stop at
any byte. `POST /v1/messages` is the `anthropic` kind and any path ending in `/responses` the
`openai` kind; the model is the one the body names. Each answer streams as server-sent events, one
event per piece: reasoning first, then text, then each tool choice whole, then the usage and why it
ended. Anthropic's usage carries the input tokens less those the cache read or wrote, as Anthropic
sends them, so rig adding them back gives the scripted input; a counter that is not scripted is not
sent. Only the control port answers `GET /ready`; the provider port answers it `404`.

With nothing scripted for a model, `unscripted` answers a request by fixed rules, over the tools the
request lists, so an agent it has never seen can be tried without a real model. The first that
applies decides:

| The request last says | The answer |
|---|---|
| A tool's result | That result's text. |
| `add a note <text>`, or exactly `list my notes` | Chooses `add_note` with `{"text": "<text>"}`, or `list_notes` with `{}`; only when the request lists that tool, or no tool at all. |
| `/<tool> {json}` | Chooses that tool with that input as given, even one its schema refuses, so the platform's own refusal can be seen. With no JSON, `{}`. |
| A message that names a tool, by its name or its name's words in a row, in any case | Chooses that tool. When it takes a single text (its only field, or the only one it requires, with no `enum`, `const`, `format` or `pattern`), the rest of the message is that text, less a `:` after the name; otherwise its input is `{}`. `show`, with which an agent shows a screen, is chosen only by `/show {json}`. |
| Anything else | That it is a test model, each tool with a line that calls it when typed, and that a real key is set with `aikuora keys set <kind>`, the kind of the request's dialect. |

For example, a tool `water_fern` that takes `{"place": <text>}` is chosen with `{"place": "in the hall"}`
by both `water fern in the hall` and `/water_fern {"place": "in the hall"}`; `water the fern` does
not name it.

- When a message names two tools, the one named first is chosen; of two named at the same place, the
  one whose name has more words; and then the one the request lists first.
- When the tool requires more than the message gives, or the JSON is broken or no object, nothing is
  called: the answer says why and gives the tool's example.
- `example` makes each example from the tool's schema: the fields it requires, or its only one, each
  with the value the schema gives (`const`, `default`, `examples`, `enum`) or one its type, format
  and limits take. A text with a `pattern` needs one of those values for its example to work.

## Control interface

- `POST /script` with `{"model", "answers": [...], "wait"?}` queues the answers, one per request to
  that model, after any already queued, and answers `204`. With `"wait": true`, from then on a
  request with nothing queued waits for the next script instead of the answer of the rules.
  A script with any member it does not know, here or in an answer, is refused with `422`, naming
  it.
- `POST /release?model=<model>` releases the answer that model holds: `204`, or `404` when it holds
  none.
- `GET /requests?model=<model>` gives what that model was asked, in order, each
  `{"method", "path", "headers": [[name, value], ...], "body"}`, header names in lowercase; `[]` for
  nothing. Without a model, `400`.
- `GET /ready` answers `200 ready`.

An answer's members, each optional:

| Member | What it does |
|---|---|
| `text` | The pieces of text, one event each. |
| `reasoning` | The pieces of reasoning, one event each, before the text. |
| `choices` | `[{"tool", "input"}]`, the tools chosen, after the text, each with the id `call_<index>`. |
| `usage` | `{input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, reasoning_tokens}`, each sent only when present. |
| `fail` | A status from 400 to 599, answered with that provider's own error body, or `"input_too_long"`, answered as the provider answers an input longer than the model reads. |
| `retry_after` | The seconds a failure asks to wait, sent as its `Retry-After` header. |
| `max_tokens` | `true` ends the answer at the model's output limit: Anthropic's `stop_reason` `max_tokens`, or Responses' `response.incomplete` for `max_output_tokens`. |
| `drop` | Closes the connection after the pieces, without ending the body, or before the first byte when there are none. |
| `hold` | Sends nothing until released. |
| `hold_after` | Sends that many pieces, reasoning first, and holds the rest until released. |
| `raw` | Bytes sent as they are instead of the pieces, in no event of the dialect. |
| `repeat` | How many times `raw` is sent; once when absent. |

## Contracts

None of its own. It speaks Anthropic's Messages API and OpenAI's Responses API as rig reads them,
and its control interface is the one above.

## Use cases

```mermaid
sequenceDiagram
  participant T as test
  participant C as control port
  participant E as egress
  participant P as provider port
  T->>C: POST /script {model, answers}
  E->>P: a model call
  P->>P: record it, take the next answer, or the one the fixed rules give
  P-->>E: the answer, streamed, held, dropped or failed as scripted
  T->>C: POST /release?model= when it holds
  T->>C: GET /requests?model=
  C-->>T: what the model was asked
```
