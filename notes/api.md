# Rust API
> Summary: The shape of the `osis` API and why: typed keys, `at`, writes, listings and listeners, undo, text sessions, sharing, sync, errors, the footguns it closes, rejected shapes. Contracts are in the rustdoc. Not built: issues/api-deferred.md.

The rules it is judged by: notes/api-design.md. How it is built: notes/api-implementation.md. Each call's contract is its rustdoc (`core/osis/src`). Vocabulary is vision's and notes/terms.md: units, keys in use and compaction appear in nothing public.

- A role says who may; `sync` says where data goes. `grant` and `share` are separate concepts.
- No history is the default and unnamed. The costly choice is named for what it does (`RetentionEntry::purge_on_replace`).
- Internals live in doc-hidden `osis::internals`, for `inspect`, tests and benches, never for apps.

## Handle and lifecycle
- Clones of `Osis` share one node, which closes with the last. `close()` answers `Closed` once nothing of the node is left on any runtime, or `StillOpen` at once while other handles exist.
- Without a `runtime` everything local works, and calls that wait for another node fail `Network`. `Config::dial` is a list of nodes to try: never a filter, never stored.
- `node_root()` is the node root, a thing; `node_actor()` the node's actor; `author()` whom a handle writes as: the node's actor, or a client's own. There is no `me`: a person's is their account, which is a library's concept.
- `Time` is the one public time type. `now()` is the node's clock, which stamps commits.

## Keys
- The API takes a typed key, never a bare name: a generated constant, or a `DynamicAspectKey` typed by a schema registered at run time. A write is checked against the writer's schema.
- **Value and signal keys differ at compile time** (notes/listeners.md, Key types).
- `osis::core` exports only what apps read and write by key. The rest is reached through calls.

## Reads
- `db.at(tid, key).get()`, `.path(p).get()`, `.path(p).stream()`. Values are plain snapshots.
- Every read returns `Result`: a node that cannot answer is `Network`, never a default. Deleted and never written are not told apart. A thing's mint admin is not exposed: it is history.
- `created` and `changed` are the earlier of written and received: one rule for clock skew, and no time field for apps to write.
- **The read limit** bounds memory, not bytes of value (notes/decode-bounds.md). Past it a read is `TooLarge`: stream it, or read by path.
- `ReadOnly` has every read and nothing else, and `Osis` derefs to it, so a read path that takes it cannot write.

## Watching
- `on_change` is taken together with the current value and calls back once with it, then at every change, so nothing is missed in between. Other listeners: notes/listeners.md.
- `Change` carries where it came from: local, remote, or `Derived` when a read changed with no new commit, as at an expiry.
- `Subscription` ends when dropped.
- Callbacks run one at a time in commit order, on a thread of osis's own or where the app calls `settle()` (`Dispatcher`). A slow one delays later callbacks, never writes or sync.

### Tracked reads
`db.tracking(&set)` gives a `ReadOnly` whose every read also subscribes at its own address. The caller makes that handle: nothing subscribes by itself.

## Writes
A `Write` gathers operations, and `commit()` makes one commit of them, of any size, or fails `Invalid` naming what clashed (durable beside ephemeral), before anything applies. It never splits. What a write says of one aspect (`purge_by`, `expires`, `purge_on_replace`, on `at`) is that aspect's alone, over the thing's setting and the key's default.
- `set` makes the value equal, by a diff against what is stored, so an untouched field that differs is written back. It is for derived data and imports.
- **`edit(&base, &new)`** writes only what the user changed since the app showed `base`: the rule for anything a user edits.
- `overwrite` always writes the whole value.
- Path operations work at any depth. One into a missing map entry creates it, so two first reactions both count.
- `create(admin, expires)` has no default admin, as where a thing lives decides its readers and its cost. The same write must hold the thing somewhere.
- **Roles are checked before signing**, so no write is made to be rejected elsewhere. `role_on` shares the rule.
- `db.destroy(tid)` destroys a thing: later writes are ignored, and it cannot be undone. It is a role commit (spec/history.md §11), so a call of its own, as `grant` is.
- Reads inside a write see committed state only.

- **One write, one actor.** A write is by the actor that may make all of it: the best role, then the nearest to the node. `act_as` names another. Where nobody may make all, it is `Invalid` and says who may write which thing; naming one, in `act_as` or as a mint admin, whom this node does not act as is `NotActing`. What is written on the node root goes beside it.
- **Who wrote it**: `Stamp::author` is the actor everybody sees, `Stamp::behind` who wrote as it, one step in at a time, for those with a role behind it. Undo goes over what this node made as whichever actor.

## Text editing sessions
`edit_text()` gives a buffer for a UI. `edit(&base, &new)` says what the user did to the text it showed, never an index that may have moved. It commits after a pause, on `commit()` and on drop. It follows its field, whoever writes it (notes/listeners.md, Text sessions), and never recreates a thing deleted meanwhile.

## Signals
A signal has no current value: it is fired, listed by `fired` and heard by `on_fire`, at its key alone. Ephemeral ones are best effort and held by nobody; give them a sequence number, as a node on several relays may see one twice. Editing one: notes/listeners.md, Signal edits.

## Commits
One `Commit` type for all that is listed, heard or made (notes/listeners.md, The commit). Listings are paged.
- **Delete for everyone** is a purge, judged by who may purge each write (spec/history.md §2). Purging a live value shows what it had replaced.
- **Undo/redo** go back over what this node made in a scope, or for a client what it made. `revert(id)` is for another's. `undo_target` names what would be undone, for a button's label. Only accessible history can be undone.

## Large values
Reads give whole values up to the limit; `stream()` holds a chunk at a time. Links never appear in values. `set_stream` still holds the value whole (issues/api-deferred.md).

## Backlinks
A value names a thing only as `Strong` or `Weak`, and the compiler makes the writer choose. `backlinks` pages the things whose current values reference a thing, from data this node holds and may read.

## Sharing and roles
Each call is one role commit made locally.
- What a node holds is written with `Write::hold`. A grant alone makes no node hold anything.
- `grant` never lowers: that takes `set_role`, which also changes keys. It needs the other known here (`UnknownActor`; `wait_known` waits for it) and tells them nothing: hand them `locator(t)`.
- `may_grant` is a flag, up to the actor's own role. To let someone add readers only: notes/permissions.md, May-grant.
- `GrantOpts::reads`: a new actor reads everything by default; one granted `FromNow` is shown what came before only by `Reads::All`.
- **A thing has grants, an actor acts**: a thing is named by a `Tid`, an actor by an `ActorId`, 43 characters of its own text form, so neither is taken for the other: by the compiler in Rust, and in the CLI by an error that says which call gives the actor. `make_actor(thing)` gives a thing one, `actors(thing)` names it, and grants go to it. A link is an actor too, and known by it (`LinkInfo::actor`, `end_link`). An actor's ID is the same to everybody, so it can be stored and handed on; the thing behind it is seen by those with a role there alone. A schema has no type for an actor: an aspect holding one is `blob`, and a library types its key itself. Rejected: showing a thing in place of its actor to those behind it. An app would store a tid that others cannot resolve, and leak the thing.
- **As whom**: `act_as(actor)` names it, else the node picks one actor that may make the whole write. Where none may, the write is refused: a commit is one actor's. `Stamp::author` is the actor the thing knows, `Stamp::behind` who wrote it behind that one, one step in at a time, as far as this node may see. "Is this mine" is asked of the account.
- **The public** is the actor `ActorId::PUBLIC`, through the ordinary calls.
- **Links**: `make_link` gives one with a secret, `locator` one without, which reaches only where the redeemer may already read. A link is kept on a thing the caller names (`kept_on`), and what is redeemed is held from one (`held_from`), each written as whom this node writes it; so a person's go on their home, and each of their nodes lists and ends them. Whoever joins has a grant of their own. `redeem` returns once this node holds the role.
- **Addresses** carry the node's name for its actor (`url#key.name`), without which nobody answers there. A server granted sync is found by that.
- `grants` lists all there is to see of a thing: each actor and its role. That none are shown it does not say (issues/grants-not-shown-read-empty.md).
- **Lowering and vouching**: a revoke is stamped at once, with what its writer had received, and nothing waits before it. Other nodes vouch unasked for what it left out; what reached nobody in time is lost, and a new grant brings none of it back. To keep more, `wait_synced` first, then revoke anyway. Rejected: a timeout or a sync inside the call, and backdating a revoke.

### The last admin
A call that would leave a thing with no admin is refused (`LeavesNoAdmin`) unless it says that is meant. It is an option, not a second call. No reader judges it, so two admins leaving at once can still leave a thing with none (spec/permissions.md §1.4).

### Forks
Settled per node, never as a data write. `forks()` lists the open ones, `choose_side` takes one for this node, or ends the fork for everybody where one of two parties takes the removal of itself, and a notification tells of each. With no side taken the thing is pending: every read or write of it, and of what is reached by its actor alone, fails `Pending`, its own error so an app can offer the choice. Whether the list should be data: issues/fork-state-on-the-node-root.md.

## Sync configuration and status
- An `Address` is a URL and a node's key. A node has one key wherever it listens, and `rotate_peer_address` changes it.
- At a `unix://` path the kernel admits only this user's processes, each acting as the node.
- `status()` tells whether any node is connected (not how many: connections are one per pair of actors, and which of them are one node nobody tells), and, per thing this node holds, whether it is synced, syncing, not connected or stranded, and whose writes stranded it.
- **Futures** resolve on any runtime and take no timeout: the caller wraps and drops them.

## Errors
Engine errors become API errors in one place. Problems that are not the caller's error, peer-caused ones among them, are signals on the node root (notes/notifications.md), never errors.
- **A write's `Err` means it did not apply**, except `OutcomeUnknown`: it may have; read before repeating.
- A call of several steps (`set_role`, `leave`, `remove_client`) may fail after its first ones landed. Its docs say so, and calling it again finishes it.
- **A failed durable write closes the node.** Later calls fail `Closed`; open the store again.
- `NoStore`, from `open`, is the one failure an app answers with `create`: nothing was ever there. A store missing a file, or damaged, is `Storage`, whose text names the file and what helps. `InUse` is apart: nothing is wrong with the store, so an app must not offer to replace it.

## Typed reads
Stored data never fails a typed read. An unknown case or a wrong type reads `None`, with a notification: one odd write by another must not fail a screen. Path reads get the good elements beside a bad one, and untyped reads always show what is stored.

## Attribution
The API reports only authorship it can verify, from the signed header of a commit held here. A value known only from a snapshot reports the snapshot, or nothing. To keep proof of every author, keep the aspect's history for ever.

## Footguns closed
Keep them closed. A form saved with `set` wipes what another node added (`edit`, path operations). A repeated message is lost to `set` (a log of events is a signal). A listener never ended, or a change missed before it began (`Subscription`, `on_change` with its first call). A callback deadlocks (none runs under a lock). A commit per keystroke (the text session).

## Rejected shapes
- Everything `async`: local operations never wait, and every GUI would carry a runtime.
- An entity layer typing whole things: aspects belong to different schemas and apps.
- Reads that subscribe through an ambient context: hidden.
- `set` diffing against the app's last read: `edit` takes the base.
