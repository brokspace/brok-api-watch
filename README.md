<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/brokspace-on-dark.svg">
    <img src=".github/assets/brokspace.svg" alt="Brokspace" height="44">
  </picture>
</p>
# brok-api-watch

A [Brokspace](https://github.com/brokspace/brok) **shard** for a Meta Workspace: when the API of one repository
changes, it tells you which repositories that consume it **may be affected**, with the lines that rely on it.

```text
brok-agent --file:changed (member: api)--> bus --> brok-api-watch --api:affected--> bus
                                                        |
                                                        +--> .brokspace/reports/api-watch-api.md
```

It reads the contract files of a member (OpenAPI or Swagger, protobuf, GraphQL schemas and route files), compares them
with how they were, and searches the members related to it with `consumes_api` for the places that use what was
**removed or changed**. Nothing is written in a member, and it uses no network.

## Use it

You need brok 0.19 or newer and brok-agent 0.6 or newer.

```sh
cd ~/projects/shop                           # the directory that coordinates the repositories
brok workspace add ../api
brok workspace add ../web
brok workspace relate web consumes_api api   # web calls the API of api
brok shard install brok-api-watch            # shows the permissions and asks before installing
```

Turn on the agent's member watcher (off by default) in `.brokspace/brok.yml`, then start brok:

```yaml
shards:
  brok-agent:
    settings:
      watch_members: true
```

```sh
brok start
```

Edit `../api/openapi.yaml` and remove an operation. Within a moment `.brokspace/reports/api-watch-api.md` says:

```text
## `GET /users/{id}` removed (in `openapi.yaml`)

- `web:src/api/users.ts:4`: `return fetch(`/users/${id}`).then((r) => r.json())`
- `web:src/api/users.ts:3`: `export async function getUserById(id: string) {`
```

and an `api:affected` event is published (`brok bus tail 'api:*'`) for anything that wants to react, such as a
notification. The report is replaced on each change, one file per provider.

## What it notices

| File | Declarations | Searched in the consumers as |
|---|---|---|
| OpenAPI / Swagger (`openapi.yaml`, `swagger.json`, `api.yaml`, `spec.json`) | `METHOD /path`, with its parameters, bodies and responses, `$ref`s followed | the path (`/users/{id}` matches `/users/${id}`, `/users/:id`, `/users/42`) and the `operationId` |
| Protobuf (`*.proto`) | `rpc`s and `message`s | the name as `GetUser`, `getUser`, `get_user` |
| GraphQL SDL (`*.graphql`, `*.gql`) | fields and types | the field name, only in files that use GraphQL |
| Route files (`routes/`, `*.controller.ts`, `urls.py`, ...) | `app.get('/x')`, `@GetMapping`, `HandleFunc`, `path()` | the path |

A change is a declaration that is **removed** or whose contract **changed**. Added declarations are not reported
(nothing relies on them yet), and neither are edits to descriptions, summaries, examples, tags, comments or
formatting, nor a changed handler behind the same route. A file that is half typed, or no longer parses, is
ignored until it does.

## It says "possibly", on purpose

This is a text search. It finds leads, not proof:

- It misses calls built at run time and clients generated under another name.
- It also finds look-alikes: a front-end page at `/users/42` is not the API, and a local `getUser()` is not the
  RPC. Documentation files (`.md`, `.txt`) are not searched, copies of an API definition in a consumer are skipped,
  and a consumer's own route definitions are not counted as calls.
- A path too generic to search (`/`, `/{id}`), a name shorter than four letters, and fields as common as `id` or
  `name` are not searched. The report says "Not searched" for them.
- It compares with the files as they were **when the shard started** (or first seen), so a change made while it
  was not running is not noticed.
- Route files are matched by name and by lines such as `app.get('/x')`: a controller with a prefix on the class
  (`@Controller('users')` then `@Get(':id')`) is not understood.

### Measured false positives

`cargo test --test measure -- --nocapture` runs eleven realistic edits (a removed operation, a changed schema,
a changed request body, a removed RPC, GraphQL field, route) on the example in `tests/fixture`: a provider with
OpenAPI, protobuf, GraphQL and route files, and a consumer with real uses and look-alikes. On it, **3 of 19 cited
lines are not real uses (16%), and all 16 real uses are found**. The test fails above 25% false positives or
below 85% found. It is one small example, written alongside the shard: expect more on a real code base, which is
why the report says "possibly" and cites the line so that you can judge in seconds.

## Settings

`shards.brok-api-watch.settings` in `brok.yml`:

| Setting | Default | Meaning |
|---|---|---|
| `max_citations` | `3` | Places cited for each changed declaration (1 to 20). The report says how many more were found. |

## Permissions

Declared in `shard.json` and shown when you install it: it reads the workspace (the members it reads are the ones
Brokspace lists for it, [permissions are advisory](https://github.com/brokspace/brok/blob/main/docs/adr/0004-advisory-filesystem-and-network-sandbox.md)),
writes only `.brokspace/reports/` (to a new file that it then renames over the report, and never through a symbolic link), and has no network. Consumers are read, never written, and `.gitignore`d files
are not searched. It follows no symbolic link in a member: a contract file or a folder that is a link is
skipped, and what was known of the file is kept.

## Topic

`api:affected` payload (published only when a place was found):

```json
{
  "provider": "api",
  "report": ".brokspace/reports/api-watch-api.md",
  "findings": [
    {
      "file": "openapi.yaml",
      "symbol": "GET /users/{id}",
      "change": "removed",
      "total": 2,
      "citations": [{ "member": "web", "path": "src/api/users.ts", "line": 4, "text": "..." }]
    }
  ]
}
```

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

`src/api.rs` reads the contract files, `src/consumers.rs` searches a consumer, `src/watch.rs` compares and
analyzes, `src/report.rs` writes the report, `src/main.rs` only wires the bus. Built from the
[shard template](https://github.com/brokspace/brok-shard-template).

## License

Licensed under the [MIT license](LICENSE). Releases up to v0.1.1 remain available under `MIT OR Apache-2.0`.
