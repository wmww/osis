# Rust API
> Summary: The shape of the `osis` API and why: typed keys, `at`, writes, listings, listeners, undo and revert, backlinks, text sessions, sharing and sync, errors, rejected shapes. Not built: issues/api-deferred.md.

The rulebook: notes/api-design.md. How it is built: notes/api-implementation.md. Each call's exact contract is its rustdoc (`core/osis/src`); this note keeps the shape and the reasons.

## Words
- Vocabulary is vision/abstract-model.md and notes/terms.md: thing, aspect, reference (strong, weak), tag, holder, actor, role, node, node thing, peer, account, keys and locator. Units are internal and appear in nothing public. Old words left: issues/deprecated-terms.md.
- `Tid` and `Ak` stay; an aspect key is the whole string. **Ephemeral** is for `+` aspects. "Keep" has three uses, kept apart: a removed holder's copy is retained (`retain_copy`), `keep_alive`, `History::Keep`. History: no promise is the default and unnamed (`history: None`); the delete-on-change mode is named for what it does (`History::PurgeOnReplace`); public docs never say compaction. A role says who may, `sync` where the data goes: `grant` and `share` are separate concepts. A grant's power to grant is `may_grant`.
- Internals live in doc-hidden `osis::internals` (CLI `inspect`, tests, sim, benches; never the app or chat); generated code uses `osis::generated`. A feature gate is ruled out (notes/build-internals.md, Feature unification).

## Handle and lifecycle
- `Osis: Clone + Send + Sync`; clones share one node, which closes with the last handle. `close()` returns `Close::Closed` once nothing of the node is left on any runtime (so the app may shut its runtime down next), or `Close::StillOpen` at once while other user handles exist.
- `Osis::create(Store, Config)` makes a node and its node thing (spec/sync-set.md §1), acting for nothing else; `Osis::open` reopens. Accounts are not core's: osis-account arranges them from ordinary things (Accounts and realms).
- `Config` is all defaulted. Without a `runtime` everything local works and calls that wait on another node fail `Network`. With one, a node listens, publishes how to reach it and relays. `dial` is a dial candidate list only, never a filter and never stored. `lan` turns local-network discovery on or off. No transport to choose: QUIC.
- Identity: `node()` is the node thing (what the node signs and holds roles as, and what holds its strongs; read by the node alone until it grants a role on it, as on any thing), `author()` what a handle writes as (the node thing, or a client's thing). No `me`: a node is its node thing and a person's "me" is their account, a library concept, so neither word can be read as the other.
- A node's settings are its entry in `core::CAPS` on `settings_thing()` (the account, where a library made one), an ordinary admin-only aspect (spec/sync-set.md §1). `publish_dial_on` names the things its `dial.0` entry goes on.
- `now()` is the node's wall clock, which stamps commits; `Time` (ms since the epoch) is the one public time type.
- Clients and sources (thin clients over the unix socket, client things with secrets, `connect_node`, `set_source`): notes/client-port.md. Through a connection, data calls go to the node and the rest are `Unsupported`.

## Keys: typed aspects and signals
- The API takes an `AspectKey`, never a bare name: generated constants (`notes::BODY: Aspect<Markdown>`, carrying schema, defaults and codec) or a `DynamicAspectKey` (`Osis::aspect_key`, typed by a schema registered at run time; `untyped(ak)` for `Value` with no schema). A read through a typed key cannot be mistyped; a write through one is validated against the writer's schema. Nothing about the schema goes on the wire.
- **Value and signal keys are told apart at compile time**: codegen emits `Aspect<T>` or `Signal<T>` (`~`), and the `ValueKey`/`SignalKey` traits bound the calls, so a crossing on a generated key does not compile (compile-fail doc tests in `keys.rs`). Through a `DynamicAspectKey` a crossing read answers by the rules (a signal's `get` is absent) and a crossing write fails `commit()` with `Invalid`: a write never silently does nothing. Which calls take which: notes/listeners.md Key types.
- Markers are read from the name (`Ak::ephemeral`, `admin_only`, `signal`; spec/data-model.md §2), not from a schema flag. History is not in the key: it is the thing's `retention^.0` setting.
- `ValueType` describes a type for code not generated for it (the app's forms, the CLI); types may be recursive, so nesting is one level per ask. `Schema` is not API.
- `osis::core` exports only what apps and libraries read and write by key (`NAME`, `BODY`, `TAG`, `HOLDS`, `RETENTION`, `CAPS`, `DIAL`, `SETTINGS` and their types); the rest is reached through calls (`grants`, `created`). Read by key anyway, `roles.0` is the roster with the key grants among it (spec/data-model.md §9), absent wherever `grants` is empty.

## Reads
- `db.at(tid, key).get()`, `.path(p).get::<U>()`, `.path(p).stream()` (a string or blob of any size, `Read + Seek`). Values are snapshots: plain `Value` or generated structs, nothing reactive inside. `p![..]` builds a `Path` from literals and generated field constants.
- Every read returns `Result`: a node that cannot answer is `Network`, never a default. Deleted and never written are not told apart (`has_content` is false for both): deletion is derived, never a flag. No call reads a thing's mint admin: it is history and gives no power once its grant goes.
- A thing's times (`created`, `changed`) are shown and sorted by `min(written, received)`: one skew rule, no app-written time field.
- **Read limit**: a read that would hold more than `AppConfig::read_limit` in memory fails `TooLarge`; read it by stream or by path, which costs O(the entry) and never loads the whole. The limit bounds memory, not value bytes (notes/decode-bounds.md).
- **Read-only handle**: `ReadOnly` has every read and nothing else; `Osis` derefs to it, so a read path takes `&ReadOnly`, and a write, listener or session on it does not compile.

## Watching
- `at(tid, key).on_change(f)` is taken atomically with the current value and calls `f` once with it (`Origin::Initial`) through the dispatcher, then on every change, so nothing is missed between read and subscribe. Async code forwards it to a channel; there is no second watch type.
- `.path(p).on_change` is the same listener at any path, called when the value there differs after a transaction, whatever caused it. No changed-paths report and no map-only watch (notes/listeners.md). A listener keeps a digest of the last value, never the value.
- Also `on_thing_change`, `on_grants_change` (told when an `until` passes too), `on_status_change`, `on_backlinks_change`. `Change<T>` carries an `Origin`: `Local`/`Remote(Stamp)`, or `Derived` when a read changed with no new commit (expiry, purge, lost access, ...). `on_change` keeps its name: it is about a value changing, not about commits.
- `Subscription` is RAII; `detach()` keeps it for the node's life.
- A callback's `&Osis` reads as the subscribing handle does, and so does every read made for it. No listener captures a reader of its own.
- `AppConfig::dispatch` picks who runs callbacks, one at a time in commit order: `Dispatcher::Thread` (default), or `Dispatcher::Pump(wake)` where the thread calling `settle()` runs them, so a UI applies changes on its own thread. `wake` is called off the node lock and should only schedule a `settle`. One implementation, two drivers.
- **Tracked reads** (notes/listeners.md Every read can subscribe itself): `db.tracking(&set)` returns a `ReadOnly` whose every read is one answer plus a listener at its own address under one lock; `set.sweep()` drops those not read since. Subscribing is a handle the caller makes, never ambient.
- A slow callback delays later callbacks, never writes or sync; a callback that falls behind sees every commit's effect, coalesced.

## Writes
```
let mut w = db.write();
let note = w.create(home, None)?;                            // minted with admin home; Some(expiry): it ends then
w.hold(home, note)?;                                         // held, in the same write
w.at(note, notes::TITLE).set(&title)?;                       // make equal: diff against current state
w.at(note, notes::TASKS).edit(&shown, &edited)?;             // apply only what the user changed since `shown`
w.at(note, notes::TASKS).path(p![2, task::DONE]).set(&true)?; // path op
w.at(note, notes::BODY).overwrite(&body)?;                   // always a write, of the whole value
w.at(note, notes::VIEWS).path(p![]).contribute(&1)?;
w.at(note, key).purge_by(by).remove()?;                      // who may purge, per aspect
let done: Option<Commit> = w.commit()?;                      // one commit, or Invalid naming what clashed
```
- **Whole-value ops**: `set(&v)` makes the aspect read `v` by a structural diff against the current state (spec/crdt.md §9), so concurrent edits inside it survive but an untouched field that differs is written back; for "must be exactly this" (imports, derived data). `edit(&base, &new)` writes only what the user changed from what the app showed, so a remote change elsewhere is never overwritten: the rule for anything a user edits. `overwrite(&v)` always writes the whole value, discarding concurrent changes inside it. Not named `replace`: it says nothing against `set`.
- **Path ops** at `.path(p)` (empty path: the whole value): `set`, `overwrite`, `set_stream`, `remove`, `splice`, `move_range`, set `add`, bag `contribute`. A path op into a missing map entry creates it (spec/crdt.md §5.6), so two first reactions both count; a path through a struct field or enum case of a missing entry is `Invalid` (it would write a partial record).
- `create(admin, expires)`: a thing minted with admin `admin`. No default admin: where a thing lives decides its readers and its cost, so the caller says. Its epochs derive from its mint admin's until a rotation makes them random (spec/keys.md §3 Derived epochs), so it costs little while only its mint admin's holders hold it. The same write must hold it (`hold`, or the app's own strong), else `Invalid`; holding is not part of `create` because where the strong goes is the app's. An expiry is fixed at creation, so it is an argument, not a second call. `create_actor(admin)` mints it an actor, which alone is granted roles.
- `keep_alive(&v)` on an ephemeral key writes a value that lives while its author is there (notes/ephemeral.md).
- `hold`/`unhold` write the holder's `holds.0`; the node's own hold is the same call on `node()`.
- `purge(tid)` destroys a thing by purging its creation: gone everywhere, later writes ignored, not undoable; roles through it stand. Named for the way, not the outcome.
- Roles are checked locally before signing (`Permission { tid, needs }`): a write is never emitted to be un-merged elsewhere. `role_on` and the write check share one rule.
- **`commit()` makes one commit** over every touched thing of any size, or fails `Invalid` before anything applies; the app writes several commits if it means to, never a quiet split. What clashes: two expiries (a commit has one: `w.expires(..)`, else a created thing's, else the setting's or key's), durable beside ephemeral, an undo copying back values of different expiries (spec/history.md §14, spec/crdt.md §4.7). A write into a value expiring sooner keeps its own expiry: a reaction outlives a disappearing message.
- `Write` is `#[must_use]`; reads inside one see committed state only. `Write::act_as(X)` writes as X, where every written thing is reached through a path naming X (notes/path-form.md, Whom a write is by).
- Who may purge is per aspect (`purge_by`, default from the key); what history keeps is the thing's setting, never the write. Role-class aspects (`roles.0`, `keys.0`, `secrets.0`) are written only through the sharing calls.

## Text editing sessions
- `at(t, k).path(p).edit_text() -> TextSession`: a buffer the UI edits. `edit(&base, &new)` says what the user did to the text it showed, never an index into a buffer that may have moved, so merges the UI has not shown yet are kept.
- The session follows its field whoever writes it, reporting merged text through `on_merge` with splices so the UI can map cursors. Two sessions on one field share it; clearing a draft is a plain `remove`.
- It commits on `commit()`, after `idle_commit` of inactivity and on drop; a keystroke never waits for a save. A session never recreates a thing deleted since it knew it. This owns the "one commit per editing pause, never per keystroke" rule (notes/principles.md, Core permits).

## Signals
- A signal (`~`) has no current value; it is fired (`w.at(t, s).fire(&v)`), listed by `fired` and heard by `on_fire` at its key alone: no scope lists it and `on_change` hears none. Firing needs write.
- An ephemeral signal (`+~`) is a best-effort relay-only commit held by no one (notes/ephemeral.md). A durable fire is its own commit, never merged, listed until its keep bound, expiry or purge; undo writes nothing for it.
- **Edits**: `w.at(t, s).replace(original, &v)` fires a replacement; every read shows the fire under its own id reading its newest honored replacement, and `versions(id)` lists them (notes/signal-edits.md).
- Event-style signals should carry a sender sequence in their value: a node on several relays may see one twice.

## Commits (one model: listings, listeners, undo, redo, revert)
The design and its properties: notes/listeners.md.
- **One `Commit` type** for every commit the API shows: listed, heard, made by `w.commit()`, `revert`, `undo`, `redo`. A commit is listed at an address while it has a listed part there: in its aspect's read, in history by the thing's `retention^.0` setting, or as this node's own invalid write. Never by what is merely held, so every node holding the same commits lists the same ones, and undo writes back exactly these.
- **Listings**: `at(t, k).writes(q)`, `db.writes(&scope, q)` (value aspects), `at(t, s).fired(q)` (a signal), paged by `CommitQuery`/`CommitPage` (`at(t, k).writes` beside `db.writes(&Scope::Aspects(..))` because there a signal's key does not compile); `at(t, k).commit(id)` reads one (a quoted message). `CommitPage::complete: false` will mean commits may yet arrive: not fetched, not absent (not built: issues/sync-unbuilt.md).
- **Listeners**: `on_write`, `on_fire`, each told per commit that may read otherwise there, `Reread` when events may have been missed, `Ended` when over. No initial call: subscribe, then read pages.
- **Delete for everyone**: `w.at(t, k).purge(Purge::Commit(id) | Author(a) | All)`, judged per delta by the purge rights (spec/history.md §2); purging a register's live write reads what it replaced (spec/crdt.md §4.7). A purged part lists as `Body::Purged` while it would have stayed in history; with no history kept it leaves no trace.
- **Undo/redo**: `revert(id)` writes a commit with the inverse writes (spec/history.md §14). `undo`/`redo` revert the handle's author's newest own in-effect commit or undo in a scope, so undo is per node; another's write is reverted by `revert`. `undo_target`/`redo_target` name what they would revert, failing as they would, so a UI labels or disables its buttons by them.
- **Kept history only**: undo, redo and revert work only while every reverted part is kept by its thing's setting and write back only from kept history, so the answer is alike on every node whatever was compacted; otherwise `NotUndoable { NotKept }` (notes/listeners.md Undo touches only kept history; spec/history.md §14).

## Large values
- Reads materialize up to the read limit; above it, `stream()` (memory bounded to a chunk plus the tree path) and path reads. `set_stream(impl Read)` writes a blob or string; `set`/`edit` accept values of any size. Links never appear in returned values; an unreadable link reads absent with an `unreadable` notification (spec/data-model.md §6).

## References
- A value names a thing only by a reference whose kind the writer always says (spec/data-model.md §3): `Strong`, `Weak`, or `Ref` for a `ref` position. There is no `Codec` for `Tid` and no `From<Tid> for Value`, so the compiler makes the writer choose rather than taking a default kind.

## Backlinks
- `db.backlinks(tid, &BacklinkQuery)` pages the things whose current values reference `tid`, at any depth, with the aspect and kind; `aspect` narrows the page and its watch to one aspect. Only data this node holds and the reader may read counts (notes/engine-refs.md). `on_backlinks_change` re-delivers the page when it reads otherwise. The query shape matches `CommitQuery`/`CommitPage`.
- Queries over things (a timeline, a feed) are not built (issues/api-deferred.md); a future one takes the backlinks paging and listener shape.

## Sharing and roles
Each call is one role commit made locally (spec/permissions.md §2), synchronous unless it waits on another node. Calls and options: `share.rs` rustdoc.
- **The node thing** (`node()`): what this node alone holds is `Write::hold(node(), t)`; nothing else makes a node hold a thing it is granted a role on (spec/sync-set.md §2 Granted is not held).
- Every thing syncs under its own unit, its tid, from its minting (spec/sync-store.md §2); a share stops by removing its holders.
- `grant(t, holder, role, GrantOpts)`, `set_role`, `leave`, `grants`, `holders`. `grant` never lowers: lowering takes `set_role`, which carries the rotation. `may_grant` is a flag up to the holder's own role, not a role of its own: to let someone add readers and no more, a thing holds read with the flag and the person holds the flag on that thing. `retain_copy` is `Invalid` without `until`: one field beside `until` reads simpler than an `until` struct. `grant` needs the holder's current keys (`UnknownKeys` otherwise; notes/keys-holders.md); core tells the holder nothing, and `locator(t)` is what an app hands it.
- `GrantOpts::reads` (`Kept` default, `FromNow`, `All`; spec/keys.md §8 Without history): showing earlier writes is never a default (notes/api-design.md, Explicit where a wrong default is silent). Not "history": that word is the retention setting's.
- **The public** is the holder `Tid::PUBLIC`, granted and removed by the ordinary calls (read only): one more holder value costs no concept.
- **The last admin**: a call whose role commit, in this node's walk with it applied, leaves a thing that had an **untimed admin** with none is `LeavesNoAdmin` unless its `leave_adminless` says it is meant; an option, not a second call, since the write is the same and only its intent differs. An untimed admin is a holder of an admin grant on the thing itself with no `until`: a thing, a key or the record grant, while it stands; a timed admin grant or admin through another path is none. It covers every grant write: removing or lowering the last untimed admin's grant (below admin, or to a timed one) and a leave; not a close or an `until` passing. A removal's list drops none of its writer's held writes, so it leaves no other thing adminless there. Nothing goes on the wire and no reader judges it, so two admins leaving at once, each seeing the other, leave a thing adminless (spec/permissions.md §1.6 With no admin left).
- **Links**: `make_link(t, role, admin, LinkOpts)` a share link (a secret), `locator(t)` one with no secret that reaches where the redeemer may already read. Separate calls because the contract differs. `Link::id` names a share link to its sharer (`end_link`; its joiners are `LinkId::thing`'s holders). The link's key thing is minted with the `admin` the caller names (the account, so every node of it lists and ends the link): deriving it from the sharer's path would make the account's first node list nothing. Every link names this node, then `Config::dial`'s: no `direct` option. Whoever admins K holds through K, so the sharer's leave of the target takes its admin of K too; sparing K would leave the sharer its role, no leave. `redeem` returns once this node holds a role on the target, so a read after it cannot confuse "not here yet" with "absent"; a redeem that cannot reach the link's node fails `Network`, keeping nothing. Link lifecycle: notes/links.md.
- **By hand**: `keys(t)` shows a thing's current keys and `grant_keys` grants the thing they belong to: the one way to grant a thing whose keys this node does not hold through holding. Pairing uses it.
- **Forks** between admins are settled per node, never as a data write: `forks()` lists the open ones (`Fork`, a plain struct), `choose_side(ForkId, core::ForkSide)` takes one, and a `fork` notification tells when one is found (notes/forks.md). The side type is the notification's own `core::ForkSide`: one type for one concept. Whether the listing should become an aspect of the node thing: issues/fork-state-on-the-node-thing.md. A fork listed with no side (`side: None`) holds its thing and what it holds roles on pending (spec/validity.md §5.2 Pending): every read or write of one fails `Pending { tid }`, its own error so an app can offer the choice, as a thing not synced fails (vision/forks.md). Reads of a thing a pending one references by strongs read as not held: the node keeps the pending one as a blind store does and holds nothing through it.

## Accounts and realms (osis-account, libs/account)
A library over the public API, not part of it: what an account is belongs above core (notes/api-design.md). `Account` (`make`, `of`, `thing`, `realm`, `nodes`, `remove_node`, `offer_pairing`, `pair`) and `Realm` (`make`, `profile`, `contact_link`, `add_contact`, `profile_of`, `remove_contact`, `contact_links`). Contacts are share links to a realm's profile. Design: notes/accounts.md (The account library), notes/realms.md; schema: schema/realm.osis.

## Sync configuration and status
- `Address` is a transport URL plus a node's key. A node is reached at its one key wherever it listens: `listen(&[Url])` binds URLs (not persisted) serving sync and the client port; `rotate_peer_address` moves them to a new key. The scheme picks the kind, one call for both: at a `unix://` path (`socket_url(store)` names a store's) the kernel admits only this user's processes, each the node itself, so `connect` takes a `NodeLogin::Socket(url)` there and a `NodeLogin::Client { addr, secret }` anywhere else. `connect_node` takes only a client login: a node is another's client only as a client thing of it.
- `status()` gives per thing this node holds, read or kept in a blind store (`Status::things`, `ThingSync`; never a thing followed only as a stub, which it does not hold) its state (`Synced`, `Syncing`, `NotConnected`, `Stranded`, with `stranded_by`: whose writes stranded it, and what each did), heard by `on_status_change`. Sync units never appear: a thing's status, a source (`set_source`) and a stranded error name things. `wait_synced(scope)` waits for `Synced`, failing `Stranded` on a stranded unit (spec/sync-status.md §3).
- **Futures** resolve through a channel from the node's runtime, so they can be awaited on any runtime. No call takes a timeout: a future cancels on drop and the caller wraps it in its own runtime's timeout.

## Notifications
Where problems that are not the caller's error go: data refused from a peer, a fault, a fork, a strong whose target is not held, stranded sync, an own write turned invalid. Each is a fire of `core::NOTIFICATION` on the node thing, by the node (notes/notifications.md): an app lists them with `fired`, hears them with `on_fire`, keeps them as the node thing's `RETENTION` says; no call, type or wire row exists for them alone. `Notification` holds a typed `kind` naming what it is about by weaks and IDs (never another thing's content), a `message` for a person, `details` for a developer, and `count`, `first`, `last`: occurrences coalesce into one report per kind and subject, its later counts edits of the fire. A kind this build does not know reads `kind: None`, the text still there. Apps may log, surface or ignore them; correctness never depends on anyone reading one. Connection events go to the `tracing` log, never here. A client with a thing of its own reads none. `lost_access` names only the thing, not who removed this node (issues/api-deferred.md).

## Errors
`error.rs`. Peer-caused problems are notifications, never errors. Engine errors map to API errors in one place, never at a call site. `InUse` (a store another open node holds, in this process or another, in a directory or in memory) is apart from `Storage` because nothing is wrong with the store: an app must not offer to replace it.
- **A write's `Err` means it did not apply**, but for `OutcomeUnknown`: a write through another node whose reply was lost, or one whose local storage failed to confirm it (a failed sync). One meaning: it may have applied, read before repeating it. Work after a write's commit (the step's end, a report of the commit) never fails the call. A call of several steps (`set_role`, `leave`, `remove_client`; `rotate_peer_address`, whose new key is stored before its listeners move) may fail after its first ones landed: its docs say so, and calling it again finishes it. Any other call is one commit, or builds every part before any lands (`add_client` mints its thing and lists it in one commit; a write firing signals on the node thing and on others builds both relay-only commits before either fires).
- **A failed durable write closes the node** (notes/local-store.md, Failed writes): the write whose commit failed answers `Storage` (or `OutcomeUnknown`), and every call after fails `Closed`, as after `close`; the app opens the store again, which reads what committed and fires a `store` notification: the last session ended without closing.

## Typed reads
Stored data never fails a read on typed grounds (spec/versioning.md §5): an unknown enum case, a type mismatch or a missing field reads `None` with a `mismatch` notification. `Error::Type` is only for what the caller passes. Synced data is other writers' input and an app cannot act on an error, so one odd thing must not fail a screen read; one read call, no lenient variant. Path reads get the good elements of a collection with one bad one; untyped `Value` reads always show what is stored. Codegen warns on `list<struct>` aspects: concurrent record edits belong in a `map` or path ops (notes/versioning.md).

## Attribution
The API reports only verifiable authorship: who wrote something and when comes from the signed header of a commit held here, never from another commit's claim (a compaction snapshot vouches for writes without naming their authors). No type carries an "unverified" flag; what cannot be verified is not reported. A listing shows held commits under their own headers (a snapshot as itself); a value known only from a snapshot reports the snapshot or nothing. Provable authorship of every write (audit trails) is a setting entry keeping the aspect's history forever (`History::FOREVER`).
- The history setting is written as `w.at(t, core::RETENTION).set(&setting)` by an admin, no API of its own (spec/history.md §3 The setting). Validity of no other write depends on it.

## Lowering and addenda
A lowering is stamped at once with the lowering node's own receipts as its frontier (notes/removal.md); nothing waits before it (`set_role`, `end_link`, `remove_node`, a chat kick), and there are no `_now` twins. Writers answer an applied removal with addenda carrying what the frontier left out (spec/validity.md §2.4 Writing addenda); edits that reached no writer in time are lost. To keep more: `wait_synced(SyncScope::Thing(t))` under the caller's timeout, then remove regardless. Rejected: a timeout in the API (`Try(d)`), a pre-sync inside `set_role` (slow by default and still could not close the gap), `Backdate`, a "cut access only" removal (`until` = now leaves a permanent backdating window), third-party receipts for role writes (they fail the fixpoint model).

## Footguns closed (keep them closed)
- Read-modify-write clobber (a form saved with `set` wipes a tag another node added): `edit(base, new)` and path ops.
- Out of memory on a large value: the read limit; streaming and path reads.
- `set` losing a repeated message on a log: its doc says so; `overwrite` always writes, and a log of events is a signal.
- A forgotten unsubscribe: RAII `Subscription`.
- A change missed between read and subscribe, or a first call on the registering thread: atomic `on_change`, initial call through the dispatcher.
- Writes a node may not make, emitted and un-merged elsewhere: roles checked at commit.
- `async` reads forcing a runtime into GUI apps: a synchronous data API.
- Per-keystroke commits: the text session.
- A role lowered without syncing what the holder wrote: addenda, and `wait_synced` first.
- Deadlock or reentrancy in callbacks: no callback under a lock, any API usable from one.
- Secrets in the API: none; the link seed only in the link.

## Surface
What the crate exports, by area; each call's contract is its rustdoc. A change to the API updates this list.
- Handle: `Osis` (`create`, `open`, `close`, `downgrade`, `settle`, `register_schema`, `now`, `write`, `tracking`), `ReadOnly` (`node`, `author`, `settings_thing`, `aspect_key`, `has_store`), `WeakOsis`, `Close`, `Config`, `AppConfig`, `Store`, `MemStore`, `Runtime`, `Lan`, `Dispatcher`.
- Keys and values: `AspectKey`, `ValueKey`, `SignalKey`, `Aspect`, `Signal`, `DynamicAspectKey`, `core`, `ValueType` (`NestedType`, `RecordField`, `TypeCase`), `Path`/`p!`/`Step`, `Codec`, `Value` and its parts, `Tid`, `Ak`, `Ref`/`Strong`/`Weak`/`RefKind`, `Role`, `Time`, `PurgeBy`.
- Reads: `at(..).get`, `.path(..).get`/`stream` (`ValueStream`), `aspects`, `grants` (`Grant`, `Grants`), `role_on`, `has_content`, `created`, `changed` (`Stamp`), `holds`, `backlinks` (`BacklinkQuery`, `BacklinkPage`, `Backlink`), `ReadSet`.
- Watching: `on_change`, `on_thing_change`, `on_grants_change`, `on_backlinks_change`, `on_status_change`, `on_write`, `on_fire` (`Change`, `Origin`, `DerivedFrom`, `CommitEvent`, `Subscription`).
- Writes: `Write` (`create`, `create_actor`, `hold`, `unhold`, `purge`, `act_as`, `expires`, `at`, `commit`), `AspectWrite`/`PathWrite` ops, `Expiry`, `Purge`, `SpliceItems`, `keep_alive` (`KeepAlive`), `edit_text` (`TextSession`, `Splice`).
- Commits: `writes`, `fired`, `versions`, `commit`, `undo`, `redo`, `undo_target`, `redo_target`, `revert` (`Commit`, `CommitId`, `CommitPos`, `CommitFrom`, `CommitKind`, `CommitQuery`, `CommitPage`, `Part`, `Body`, `Scope`, `NotUndoableReason`), `History`.
- Sharing: `grant` (`GrantOpts`, `Reads`), `set_role`, `leave` (`SetRoleOpts`), `holders` (`Holder`, `HolderKind`), `set_actor`, `keys`/`grant_keys` (`Keys`), `retained_copies`, `drop_retained_copy`, `make_link` (`LinkOpts`), `locator`, `redeem`, `links` (`LinkInfo`), `end_link` (`Link`, `LinkId`), `forks`/`choose_side` (`Fork`, `ForkId`).
- Sync and nodes: `status` (`Status`, `ThingSync`, `SyncState`), `wait_synced` (`SyncScope`), `listen`, `socket_url`, `rotate_peer_address`, `publish_dial_on` (`Address`, `Url`), clients (`add_client`, `clients`, `remove_client`, `rotate_client_secret`; `Client`, `ClientSecret`), thin clients and sources (`connect`, `connect_node`, `disconnect_node`, `set_source`, `sources`; `NodeLogin`, `Source`).
- `Error`, `Result`. Notifications have no item of their own: fires of `core::NOTIFICATION`.

## Rejected shapes
- Everything `async`: local operations never wait, and every GUI would carry a runtime; browsers get a worker-backed synchronous store.
- `ListenerId` cancellation, or a callback invoked before `listen` returns.
- An entity/ORM layer typing whole things: aspects belong to different schemas and apps.
- Auto-subscribing reads through a thread-local or ambient context: hidden; tracking is a handle the caller makes.
- `set` diffing implicitly against the app's last read: `edit` takes the base explicitly.
- Links or a `Value::Large` variant in untyped values: the read limit plus `stream()` keeps values plain.
- A default membership or default admin.
