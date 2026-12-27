# Rust API
> Summary: The shape of the `osis` API and why: typed keys, `at`, writes, listings and listeners, undo, text sessions, sharing, sync, errors, the footguns it closes, rejected shapes. Contracts are in the rustdoc. Not built: issues/api-deferred.md.

The rules it is judged by: notes/api-design.md. How it is built: notes/api-implementation.md. Each call's contract is its rustdoc (`core/osis/src`).

## Words
Vocabulary is vision's and notes/terms.md. Units, keys in use and compaction are internal and appear in nothing public.
- A role says who may; `sync` says where data goes. `grant` and `share` are separate concepts.
- No history is the default and unnamed. The costly choice is named for what it does (`RetentionEntry::purge_on_replace`).
- Internals live in doc-hidden `osis::internals`, for `inspect`, tests and benches, never for apps.

## Handle and lifecycle
- Clones of `Osis` share one node, which closes with the last. `close()` answers `Closed` once nothing of the node is left on any runtime, or `StillOpen` at once while other handles exist.
- Without a `runtime` everything local works, and calls that wait for another node fail `Network`. `Config::dial` is a list of nodes to try: never a filter, never stored.
- `node()` is the node root; `author()` is what a handle writes as. There is no `me`: a person's is their account, which is a library's concept.
- `Time` is the one public time type. `now()` is the node's clock, which stamps commits.
- Clients: notes/client-port.md.

## Keys
- The API takes a typed key, never a bare name: a generated constant, or a `DynamicAspectKey` typed by a schema registered at run time. A read through a typed key cannot be mistyped, and a write is checked against the writer's schema.
- **Value and signal keys differ at compile time** (notes/listeners.md, Key types).
- `osis::core` exports only what apps read and write by key. The rest is reached through calls.

## Reads
- `db.at(tid, key).get()`, `.path(p).get()`, `.path(p).stream()`. Values are plain snapshots.
- Every read returns `Result`: a node that cannot answer is `Network`, never a default. Deleted and never written are not told apart.
- A thing's mint admin is not exposed: it is history, and gives no power once its grant goes.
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
A `Write` gathers operations, and `commit()` makes one commit of them, of any size, or fails `Invalid` naming what clashed, before anything applies. It never splits. What clashes: durable beside ephemeral. What a write says of one aspect (`purge_by`, `expires`, `purge_on_replace`, on `at`) is that aspect's alone, over the thing's setting and the key's default.
- `set` makes the value equal, by a diff against what is stored, so an untouched field that differs is written back. It is for derived data and imports.
- **`edit(&base, &new)`** writes only what the user changed since the app showed `base`: the rule for anything a user edits.
- `overwrite` always writes the whole value.
- Path operations work at any depth. One into a missing map entry creates it, so two first reactions both count.
- `create(admin, expires)` has no default admin, as where a thing lives decides its readers and its cost. The same write must hold the thing somewhere.
- **Roles are checked before signing**, so no write is made to be rejected elsewhere. `role_on` shares the rule.
- `db.destroy(tid)` destroys a thing: later writes are ignored, and it cannot be undone. It is a role commit (spec/history.md §11), so a call of its own, as `grant` is.
- Reads inside a write see committed state only. `act_as(X)` writes through a path naming X (notes/path-form.md).

## Text editing sessions
`edit_text()` gives a buffer for a UI. `edit(&base, &new)` says what the user did to the text it showed, never an index that may have moved. It commits after a pause, on `commit()` and on drop. It follows its field, whoever writes it (notes/listeners.md, Text sessions), and never recreates a thing deleted meanwhile.

## Signals
A signal has no current value: it is fired, listed by `fired` and heard by `on_fire`, at its key alone. Ephemeral ones are best effort and held by nobody; give them a sequence number, as a node on several relays may see one twice. Editing one: notes/listeners.md, Signal edits.

## Commits
One `Commit` type for all that is listed, heard or made (notes/listeners.md, The commit).
- Listings are paged. A page does not yet say when commits may still arrive (issues/sync-unbuilt.md).
- **Delete for everyone** is a purge, judged by who may purge each write (spec/history.md §2). Purging a live value shows what it had replaced.
- **Undo/redo** go back over the handle's author's own commits in a scope. `revert(id)` is for another's. `undo_target` names what would be undone, for a button's label. Only accessible history can be undone (notes/listeners.md, Undo touches only accessible history).

## Large values
Reads give whole values up to the limit; `stream()` holds a chunk at a time. Links never appear in values. `set_stream` still holds the value whole (issues/api-deferred.md).

## References
A value names a thing only as `Strong` or `Weak`, and the compiler makes the writer choose.

## Backlinks
`backlinks` pages the things whose current values reference a thing, from data this node holds and may read. Queries over things (a timeline) are not built.

## Sharing and roles
Each call is one role commit made locally.
- What a node holds is written with `Write::hold`. A grant alone makes no node hold anything.
- `grant` never lowers: that takes `set_role`, which also changes keys. It needs the other known here (`UnknownThing`; `wait_known` waits for it) and tells them nothing: hand them `locator(t)`.
- `may_grant` is a flag, up to the actor's own role. To let someone add readers only, give a thing read with the flag, and the person that flag on it.
- `GrantOpts::reads`: a new actor reads everything by default; one granted `FromNow` is shown what came before only by `Reads::All`.
- **The public** is the actor `Actor::PUBLIC`, through the ordinary calls.
- **Links**: `make_link` gives one with a secret, `locator` one without, which reaches only where the redeemer may already read. The link's thing is minted with an admin the caller names, so every node of the account can list and end it. `redeem` returns once this node holds the role. More: notes/links.md.
- **Key actors** are granted by their `KeyActor`, shown as text. Making one, and acting by it, is not built (issues/recovery-design.md).
- `actors` lists who holds a role, by every way; a node's own key actor is not listed behind its node root. What this node does not know of an actor reads `ActorKind::Unknown`, never a guess. That a grants are not shown it does not say (issues/roster-not-shown-reads-empty.md).

### The last admin
A call that would leave a thing with no **untimed admin** is refused (`LeavesNoAdmin`) unless it says that is meant. It is an option, not a second call. No reader judges it, so two admins leaving at once can still leave a thing with none (spec/permissions.md §1.6).

### Forks
Settled per node, never as a data write. `forks()` lists the open ones, `choose_side` takes one, and a notification tells of each. With no side taken the thing is pending: every read or write of it, and of what it holds roles on, fails `Pending`, its own error so an app can offer the choice. Whether the list should be data: issues/fork-state-on-the-node-thing.md.

## Accounts and realms
A library over this API (osis-account), not part of it: notes/accounts.md.

## Sync configuration and status
- An `Address` is a URL and a node's key. A node has one key wherever it listens, and `rotate_peer_address` changes it.
- At a `unix://` path the kernel admits only this user's processes, each acting as the node.
- `status()` tells, per thing this node holds, whether it is synced, syncing, not connected or stranded, and whose writes stranded it.
- **Futures** resolve on any runtime and take no timeout: the caller wraps and drops them.

## Notifications
Problems that are not the caller's error are signals on the node root (notes/notifications.md).

## Errors
Engine errors become API errors in one place. Peer-caused problems are notifications, never errors.
- **A write's `Err` means it did not apply**, except `OutcomeUnknown`: it may have; read before repeating.
- A call of several steps (`set_role`, `leave`, `remove_client`) may fail after its first ones landed. Its docs say so, and calling it again finishes it.
- **A failed durable write closes the node.** Later calls fail `Closed`; open the store again.
- `NoStore`, from `open`, is the one failure an app answers with `create`: nothing was ever there. A store missing a file, or damaged, is `Storage`, whose text names the file and what helps. Neither call writes over what is left.
- `InUse` is apart from `Storage`: nothing is wrong with the store, so an app must not offer to replace it.

## Typed reads
Stored data never fails a typed read. An unknown case or a wrong type reads `None`, with a notification: one odd write by another must not fail a screen. Path reads get the good elements beside a bad one, and untyped reads always show what is stored.

## Attribution
The API reports only authorship it can verify, from the signed header of a commit held here. A value known only from a snapshot reports the snapshot, or nothing. To keep proof of every author, keep the aspect's history for ever.

## Lowering and addenda
A revoke is stamped at once, with what its writer had received, and nothing waits before it. Other writers add what it left out; what reached no writer in time is lost. To keep more, `wait_synced` first, then revoke anyway. Rejected: a timeout or a sync inside the call (slow by default, and it could not close the gap), and backdating a revoke.

## Footguns closed
Keep them closed.
- A form saved with `set` wipes what another node added: `edit` and path operations.
- A large value fills memory: the read limit.
- A repeated message is lost to `set`: a log of events is a signal.
- A listener never ended, or a change missed before it began: `Subscription`, and `on_change` with its first call.
- A callback deadlocks: none runs under a lock, and any call is allowed inside one.
- Reads that need a runtime: data calls are synchronous.
- A commit per keystroke: the text session.

## Rejected shapes
- Everything `async`: local operations never wait, and every GUI would carry a runtime.
- An entity layer typing whole things: aspects belong to different schemas and apps.
- Reads that subscribe through an ambient context: hidden.
- `set` diffing against the app's last read: `edit` takes the base.
- Links shown in untyped values.
- A default admin or membership.
