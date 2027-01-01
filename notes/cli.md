# CLI
> Summary: The `osis` command line: one command is one API call, how it shares a store with a running daemon, what it waits for, streaming, editing; the value syntax, JSON mapping and exit codes.

Commands and flags are documented in `cli/src/args.rs` (`osis --help`). The value syntax, JSON mapping and exit codes below belong there too (issues/cli-docs-in-code.md).

## Design
- **One call**: a command is one API call plus parsing and printing. What the API lacks says "not built yet: NAME", never a workaround here. What only means something while a process lives has no command.
- **Store**: `-s DIR`, else `OSIS_STORE`, else `$XDG_DATA_HOME/osis/default`. The store directory also keeps the list of registered schema files. There is no other CLI state.
- **Daemon**: when the store is open elsewhere, the command runs inside the process holding it, over its socket, with the same output and exit codes (notes/client-port.md). `serve` is the one that stays for it, but the app and every command that syncs serve it too.
  - It tries once. Whoever holds the lock may be a command that does not sync and serves no socket, and retrying would make every such call wait. One that ends meanwhile fails the command with exit 6.
  - `--timeout` does not cover reaching the daemon, so a loaded machine never turns a command into "in use".
  - `inspect`, `serve`, `init` and `pair join` cannot run this way.
- **Network**: a command that talks to other nodes opens the store with sync on. Others stay local, and what they wrote goes out with the next networked one. One with sync on is on the LAN too (`--no-lan` keeps it off). `--dial ADDR` adds an address for that run.
- **Closing**: every command ends with `Osis::close`: as it ends the store is free.
- **Futures**: a command that waits on other nodes races `--timeout`, 30 s by default, and exits 6. `--timeout 0` means no limit.
- **Delivering commands**: a grant waits until what it wrote is held by a node that may hold the thing. Output comes first. On timeout the write is still durable and goes out later.
  - A link waits for nobody: it gives a role to no one yet, and waiting could never say anything true about it.
  - A revoke or a leave gives nobody anything, so it waits for nothing.
- **Streaming** (`watch`, the `--follow` forms, `serve`): runs until `--count` changes, `--timeout` or a signal. The first signal closes the store cleanly and exits 0.
- **`serve`**: prints its listening addresses, then its socket's URL once it takes clients. A script waits for that line: a command run sooner opens the store itself, and the daemon fails to start. A closed stdout does not end it.
- **Named keys**: with a registered schema, values print and parse by name and writes are checked. `--raw` shows and takes the stored, numbered form.
- **Paths**: without a schema `[n]` is a map key when writing, and is refused where the saved value is a list. It never silently writes a map over a list.
- **`write` scripts**: one script is one commit. A line's token is one value. `create --as NAME` makes `$NAME` usable after it.
- **Commits**: a write prints its commit, which `revert` takes back. `history` shows those of a thing, of an aspect (a signal's: its fires) or one with what replaced its fires. `undo` takes back what this node did last on a thing or some aspects, where history tells it, and `--next` only says what (notes/undo.md). The filters of `history` are the CLI's own.
- **Pairing** is two lines the user carries between nodes. Both commands stay until the new node's dial entry (the first new one, as none says whose it is) is on the account and at the offering node (the last act of pairing), so neither leaves the other without its one source, and an offer whose node never came adds no node.
- **Thin client**: `--node ADDR --client-secret FILE`, with no store. It has no home, so it names an admin and what to hold from when creating (`create --admin G --in H`).
- **As whom**: a write is by one actor, and what is written on a thing is written as whoever may write that thing. So `create --admin G` for another actor G of the person's takes `--in` a thing written as G, or `--in root`, and a locator of what was granted to G is redeemed with `--in` such a thing. A server joins with `--in root`: it is then found by its address alone.
- **Addresses** are `URL#KEY.NAME` as `serve` prints them. One without the name serves only where the node is known otherwise, as from a link.
- **`-v`** prints the node's notifications to stderr while a networked command runs.

## Value syntax
CBOR diagnostic notation narrowed to one printed form per value. Printer: `cli/src/text.rs` `print`; parser `parse`; property test: `parse(print(v)) == v`, numbered and named.
```text
value  := string | blob | "true" | "false" | int | float | ref | list | map | set | enum | tag
string := JSON string ("\u" escapes incl. surrogate pairs; printer escapes ", \, controls, DEL)
blob   := "b64'" base64url "'"  |  "h'" hex "'"   (hex, base64 and padding: input only; an actor's ID stands so in a value)
int    := "-"? digits                          (i64; no leading zeros)
float  := "-"? digits ("." digits)? (("e"|"E") ("+"|"-")? digits)?  with "." or exponent
        | "NaN" | "Infinity" | "-Infinity"     (printer: Rust's shortest round-trip form; -0.0)
ref    := ("strong" | "weak") "(" target ")"  |  target (input only, where the type is strong or weak)
target := tid | alias                          tid := "osis://" 32 base64url chars
list   := "[" (value ","?)* "]"                set := "#{" (value ","?)* "}"
map    := "{" (key ":" value ","?)* "}"        key := value | field-name (typed struct) | "name"
enum   := "#" (u64 | case-name) ("(" value ")")?
tag    := "tag(" u64 "," value ")"             (unknown tag; content as its value, or h'…' raw if undecodable)
alias  := "home" | "root" | "$" name          (input only; actors: "me" | "node" | "public", as arguments alone)
typed  : timestamp := RFC 3339 (bare; `T` separator; real calendar dates; printed UTC, ms when nonzero; ints accepted)
         duration  := "-"? (digits ("d"|"h"|"m"|"s"|"ms"))+   (printed largest unit first; "0s")
```
- `me` is the actor of the person's account (osis-account): whom others grant, `create`'s default admin and `leave`'s default actor. `home` holds what `me` makes: what `create` and `link redeem` hold from by default, and where links and clients are kept. `whoami` prints both, `node`, the node's actor, and `root`, the node root. Each word names one kind: a thing where an actor is asked for is an error that says how to come by its actor. On a client `me` is its actor, and it has no home; on a node acting for no account they are the node's own. `init` makes the node and its account, or the account alone where a store's node acts for none.
- A struct prints as a map with field names (unknown ids numbered); untyped it is a map with int keys. Option is `#none` / `#some(v)`. Timestamps outside years 0..=9999 print as ints.
- Whitespace anywhere between tokens; trailing commas allowed; duplicate map keys or set elements are errors; `null` is not a value. JSON input works where unambiguous: string-keyed objects read as maps, or with a schema as the struct.
- Paths: `.name`/`.id` field, `#name`/`#id` case payload, `[i]` list index, `[value]` map key, `{value}` set element; concatenated; empty = the aspect.
- Flags: durations `30s`, `5m`, `1h30m`, `0`; timestamps RFC 3339 or ms; `--purge-by` admin, author_or_admin or writer over the key's default (what history keeps is the thing's `retention^.0`); roles `read`, `write`, `admin` (`none` on `set-role`). Arguments: literal, `@FILE`, or `-` (stdin).

## JSON mapping
One JSON document per command; streaming commands print JSON lines. int → number; float → number with `.` or exponent, `"NaN"`/`"Infinity"`/`"-Infinity"` strings; string → string; strong → `{"$strong": "osis://…"}`, weak → `{"$weak": …}`; blob → `{"$blob": base64url}`; set → `{"$set": [...]}`; enum → `{"$case": name-or-id, "$payload": v}` (payload omitted when none); typed struct → object by field name (unknown ids as decimal strings); map with only string keys, none a marker (`$blob`, `$set`, `$case`, `$payload`, `$map`, `$tag`, `$bytes`, `$strong`, `$weak`) → object; every other map → `{"$map": [[k, v], …]}`, so an object never reads as a marker form; unknown tag → `{"$tag": N, "$bytes": base64url of the content}`; timestamps and durations stay ms ints. Results name tids by API names (`tid`, `thing`, `actor`, `node`, `me`, `home`, `commit`). Errors on stderr: `{"error": {"kind", "message", "tid", "needs"}}`; kind is the API `Error` variant, `Usage`, `Cli` or `Other`.

## Exit codes
| code | meaning |
|---|---|
| 0 | ok |
| 1 | other: `Storage`, `Closed`, `NotUndoable`, a command not built yet (kind `Cli`), I/O |
| 2 | usage, unparsable argument or value |
| 3 | `UnknownThing`, `UnknownActor`, absent on `get`, nothing to undo/redo, no such client, contact or node of the account |
| 4 | `Permission`, `Pending` |
| 5 | `TooLarge` |
| 6 | `Network`, `OutcomeUnknown`, timeout |
| 7 | `Invalid`, `LeavesNoAdmin` (also a schema that does not parse or check, a value not of its type, a secret its node does not take) |
| 8 | store missing, `InUse`, or (on `init`, `pair join`) a directory not empty, or a store already |

Every non-zero exit prints why on stderr, absent on `get` included (`error: absent: AK of TID`).

## Tests
`tests/it/syntax.rs` holds the round trips as properties. `tests/it/cli.rs` runs commands in process, through `osis_cli::run` with a store given.
