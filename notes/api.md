# Rust API
> Summary: The public surface of the `osis` crate that is being built, derived from notes/api-design.md: the whole listing, three programs against it, what goes and what apps lose, the build stages. Then the API as it stands until each stage lands.

The listing is the target. Built so far: writes (`Write`, `WriteAt`), roles (`set_role`, `Grant`, `RoleOpts`, `GRANTS`), watching (`watch`, `on_fire`, `settle`, `status`, `knows`) and every read of it on `Reads`, commits (`history`, `revert` in a `Write`, `Commit`) and `backlinks`. An area's part of Today below goes as its stage lands. `tools/api_count.py` counts what stands.

# Target
What it asks of the model is in issues/api-and-the-model.md. Each item names the statement of notes/api-design.md it follows from (**S1** to **S9**), or **F** and the footgun it closes.

## The listing
```rust
// ---- a node
impl Osis {                                     // derefs to Reads; clones share the node
    fn create(store: Store, net: Option<Net>) -> Result<Osis>;
    fn open(store: Store, net: Option<Net>) -> Result<Osis>;      // NoStore: nothing there, so create
    async fn connect(login: &Login) -> Result<Osis>;              // the same handle, its node elsewhere
    fn close(self) -> Result<()>;                                 // Ok: the store is free
    fn addresses(&self) -> Result<Vec<Address>>;                  // where this node listens, to hand out
    fn rotate_peer_address(&self) -> Result<()>;                  // who has an old address finds it no more (issues/api-and-the-model.md)
}
enum Store { Memory, Dir(PathBuf) }
struct Net { listen: Vec<String>, serve: bool, dial: Vec<Address>, lan: bool }   // serve: this user's programs
enum Login { Store(PathBuf), Client { at: Address, secret: Secret } }

// ---- reading: every call here can be watched
impl Reads {
    fn actor(&self) -> ActorId;                                   // whom this handle acts as
    fn node_root(&self) -> Result<Tid>;
    fn at<K: Key>(&self, thing: Tid, key: K) -> At<K>;
    fn aspects(&self, thing: Tid) -> Result<Vec<Ak>>;             // empty: nothing here
    fn backlinks(&self, thing: Tid, on: Option<&Ak>, after: Option<&Backlink>) -> Result<Page<Backlink>>;
    fn history(&self, of: &Scope, from: Start, limit: usize) -> Result<Page<Commit>>;
    fn role(&self, thing: Tid) -> Result<Option<Role>>;           // what this handle may do now
    fn actors(&self, thing: Tid) -> Result<BTreeSet<ActorId>>;
    fn knows(&self, actor: ActorId) -> Result<bool>;              // can be given a role here
    fn links(&self) -> Result<Vec<Link>>;
    fn forks(&self) -> Result<(Vec<Vec<Taking>>, usize)>;
    fn status(&self, thing: Tid) -> Result<Status>;               // of it alone; the node root: of everything here; not here: UnknownThing
}
impl At<Aspect<T>> {
    fn get(&self) -> Result<Option<T>>;
    fn stream(&self) -> Result<Option<Stream>>;                   // Read + Seek, a string or blob of any size
    fn path<U>(&self, p: Path) -> At<Aspect<U>>;
}
struct Page<T> { items: Vec<T>, more: bool }
struct Backlink { thing: Tid, aspect: Ak, strong: bool }

// ---- watching
impl Osis {
    fn watch(&self, f: impl FnMut(&Watch) + Send + 'static) -> Watch;   // f is called soon, on osis's thread, then on each change
    fn settle(&self) -> Result<()>;               // every watch has been called for what was committed so far
    fn on_fire<T>(&self, thing: Tid, signal: Signal<T>, f: impl FnMut(Result<Commit>) + Send + 'static) -> Hearing;   // Err: some may have been missed
}
impl Watch { fn read<R>(&self, f: impl Fn(&Reads) -> R) -> R; }         // listens to what f read, until called or the next read;
                                                                        // all of one moment; where what f read is erased meanwhile, f runs again

// ---- writing
impl Osis { fn write(&self) -> Write; }
impl Write {
    fn act_as(&mut self, actor: ActorId);
    fn create(&mut self, admin: ActorId, ends: Option<Time>) -> Result<Tid>;
    fn at<K: Key>(&mut self, thing: Tid, key: K) -> WriteAt<K>;
    fn revert(&mut self, id: CommitId) -> Result<()>;             // a commit by itself; fails NotUndoable at once, so a write dropped asks
    fn commit(self) -> Result<Option<CommitId>>;                  // None: nothing to change
}
impl WriteAt<K> {                                                 // said of this write alone, before the act
    fn purge_by(self, who: PurgeBy) -> Self;
    fn ends(self, at: Option<Time>) -> Self;
    fn purge_on_replace(self, on: bool) -> Self;
    fn purge(self, what: Purge) -> Result<()>;
}
impl WriteAt<Aspect<T>> {
    fn path<U>(self, p: Path) -> WriteAt<Aspect<U>>;
    fn set(self, v: &T) -> Result<()>;
    fn edit(self, base: &T, new: &T) -> Result<()>;               // F: set undoes what others changed meanwhile
    fn remove(self) -> Result<()>;
    fn add<U>(self, element: &U) -> Result<()>;                   // to a set, unread
    fn splice(self, at: Range<usize>, with: &T) -> Result<()>;    // in a list or text, unread
    fn move_range(self, from: Range<usize>, to: usize) -> Result<()>;
}
impl WriteAt<Signal<T>> {
    fn fire(self, v: &T) -> Result<()>;
    fn replace(self, fire: CommitId, v: &T) -> Result<()>;
}
enum Purge { All, Commit(CommitId) }

// ---- commits
struct Commit { id: CommitId, author: ActorId, behind: Vec<ActorId>, time: Time,
                place: Place, reverts: Option<CommitId>, in_effect: bool }
impl Commit {
    fn at<K: Key>(&self, thing: Tid, key: K) -> Option<Part<K::T>>;
    fn parts(&self) -> impl Iterator<Item = (Tid, &Ak, &Part<Value>)>;
}
struct Part<T> { body: Body<T>, edited: Option<Place> }       // edited: a fire replaced, then last
enum Body<T> { Value(Option<T>), Purged(Option<ActorId>), NotHere, TooLarge }
enum Scope { Thing(Tid), Aspects(Vec<(Tid, Ak)>), Commit(CommitId) }   // a thing: its values; a signal's aspect: its fires; a commit: it, then what replaced its fires, each as written
enum Start { Newest, Oldest, Before(Place), After(Place) }
impl Place { fn at(time: Time) -> Place; }

// ---- roles and sharing
impl Osis {
    fn set_role(&self, thing: Tid, actor: ActorId, grant: Option<Grant>, o: RoleOpts) -> Result<()>;
    fn make_actor(&self, thing: Tid) -> Result<ActorId>;
    fn destroy(&self, thing: Tid) -> Result<()>;
    fn make_link(&self, to: Tid, role: Role, kept_on: Tid, o: LinkOpts) -> Result<Link>;
    fn locator(&self, of: Tid) -> Result<Link>;
    async fn redeem(&self, link: &Link, held_from: Tid) -> Result<Tid>;
    fn choose_side(&self, taking: &Taking) -> Result<()>;
}
struct Grant { role: Role, may_grant: bool, history: bool }       // no default: F, showing history is never undone
struct RoleOpts { keep_copy: Option<bool>, leave_adminless: bool }
struct LinkOpts { until: Option<Time>, single_use: bool }
impl Link { fn target(&self) -> Tid; fn actor(&self) -> Option<ActorId>; fn opts(&self) -> LinkOpts; }
struct Taking { commit: CommitId, thing: Option<Tid>, author: ActorId, from: Option<ActorId>, stands: bool, roles: Vec<(ActorId, Role)> }
struct Status { connected: bool, state: SyncState, full: bool, stranded_by: BTreeSet<ActorId> }
enum SyncState { Synced, Syncing, NotConnected, Stranded }
impl Secret { fn random() -> Secret; fn hash(&self) -> [u8; 32]; }      // Display and FromStr: its text

// ---- keys and schemas
Aspect<T>, Signal<T>                                              // generated constants; values of a schema read at run time
impl Schema { fn parse(name: &str, source: &str) -> Result<Schema>; fn key(&self, ak: &Ak) -> Option<AnyKey>; }
enum AnyKey { Aspect(Aspect<Value>), Signal(Signal<Value>) }      // AnyKey::untyped(ak): with no schema
impl AnyKey { fn untyped(ak: &Ak) -> AnyKey; fn value_type(&self) -> Option<Type>; }

// ---- errors
enum Error { UnknownThing(Tid), UnknownActor(ActorId), Permission { thing: Tid, needs: Role }, Pending(Tid), LeavesNoAdmin(Tid),
             NotUndoable, TooLarge, Invalid(String), Network(String), OutcomeUnknown, NoStore, InUse, Storage(String), Closed }
```
**Plain values**: `Tid`, `ActorId` (`PUBLIC`), `Ak`, `Time`, `Role`, `Value`, `ValueMap`, `ValueSet`, `Float`, `Ref`, `Strong`, `Weak`, `Path`, `Step`, `p!`, `PurgeBy`, `Address`, `CommitId`, `Place`, `Type` with its records and cases, and `Codec`, which generated types implement. Each that has a text form has it by `Display` and `FromStr`.

**Core's own aspects** (`osis::core`), read, watched and where allowed written as any (S2): `NAME`, `BODY`, `TAG`, `HOLDS`, `RETENTION`; `GRANTS` (who holds which role; absent where this node is not shown it; changed by `set_role` alone); and on the node root `SETTINGS`, `DIAL_ON`, `CLIENTS`, `NOTIFICATION`. What only tools touch (`created.0`, `caps^.0`, `dial.0`) is reached by its name through core's schema.

Counted over the crate alone: 63 functions for 129, 37 public fields for 84, 38 enum cases for 103, and with what it exports of other crates about 75 names for 129.

## Why each
| item | from |
|---|---|
| `create`, `open`, `close`, `addresses` | a node and where its data is. Two ways to open: F, a mistyped path makes a new identity |
| `connect` | one API wherever the node is; S6 |
| `actor`, `node_root` | the two nouns every program starts from |
| `at`, `get`, `stream`, `path` | S2. `stream` reaches what is past memory |
| `aspects`, `backlinks` | a thing's aspects, and the reference graph backwards |
| `history` | the model's accessible history, of values and signals alike |
| `role`, `actors`, `status`, `links`, `forks` | S2: no aspect holds the answer |
| `knows` | S3: what is waited for before giving a stranger a role |
| `watch`, a watch's `read`, `on_fire` | S3 |
| `settle` | F: a program that wrote cannot otherwise tell a watch not yet called from one with nothing to say |
| `write`, `commit`, `create`, `revert` | S4 |
| `act_as` | each delta is by one actor, and everybody sees which |
| `set`, `edit`, `remove` | S5. The end is part of what `set` makes so |
| `add`, `splice`, `move_range` | S5 on what was not read; a move is no delete and insert |
| `fire`, `replace`, `purge` | the model's acts on a signal and on history (`replace`: issues/api-and-the-model.md) |
| `purge_by`, `ends`, `purge_on_replace` | S2: baked into one delta, over the thing's setting |
| `set_role`, `make_actor`, `destroy` | S4, acts that are commits of their own |
| `make_link`, `locator`, `redeem` | a role for somebody not known; where a thing is found |
| `choose_side` | a fork is settled at each node. Likely to move |

## Three programs
**A shared list.**
```rust
let db = Osis::open(Store::Dir(dir), Some(net))?;
let mut w = db.write();
let list = w.create(db.actor(), None)?;
w.at(db.node_root()?, HOLDS).add(&Strong(list))?;
w.at(list, NAME).set(&"Groceries".into())?;
w.commit()?;
send_to_bob(db.make_link(list, Role::Write, db.node_root()?, LinkOpts::default())?);

let ui = db.watch(move |w| show(w.read(|r| r.at(list, ITEMS).get())));
// the user ticks an item off the list as it was shown
let mut w = db.write();
w.at(list, ITEMS).edit(&shown, &ticked)?;
w.commit()?;
```
**A chat.**
```rust
let chat = db.redeem(&link, home).await?;
let page = db.watch(move |w| show(w.read(|r| r.history(&Scope::Aspects(vec![(chat, MSG.name())]), Start::Newest, 50))));
let mut w = db.write();
w.at(chat, MSG).fire(&Message { text, reply_to: None })?;
let sent = w.commit()?;
// whether it has left this device
let ticks = db.watch(move |w| mark(w.read(|r| r.status(chat))));
// put Mallory out
db.set_role(chat, mallory, None, RoleOpts::default())?;
```
**A tool that shows any thing, and goes on showing it.**
```rust
let w = db.watch(move |w| {
    let shown = w.read(|r| -> Result<()> {
        for ak in r.aspects(t)? {
            match schema.key(&ak).unwrap_or(AnyKey::untyped(&ak)) {
                AnyKey::Aspect(k) => println!("{ak} {:?}", r.at(t, k).get()?),
                AnyKey::Signal(_) => for c in r.history(&Scope::Aspects(vec![(t, ak)]), Start::Newest, 10)?.items { println!("{c:?}") },
            }
        }
        println!("you: {:?}, sync: {:?}", r.role(t)?, r.status(t)?.state);
        Ok(())
    });
    if let Err(e) = shown { println!("cannot say: {e}") }
});
```

## What goes, and into what
- **Reads** `settings_thing`, `publish_dial_on`: aspects of the node root. `created`: the oldest of `history`.
- **Clients** (`add_client`, `clients`, `remove_client`, `rotate_client_secret`): the aspect `CLIENTS`. Removing one is **open**: it has to shut the client out at once by one act that cannot be half done. Taking the entry out leaves the actor its roles, and destroying the thing behind it leaves the entry, so neither is that act yet: either the entry has to mean nothing without the thing, or the thing has to go with the entry.
- **Retained copies** (both calls): a thing readable with no role is one; unhold it and it goes.
- **Configuration**: `Config`, `AppConfig`, `Runtime`, `Lan`, `NodeLogin`, `Url`, `listen`, `socket_url`, `has_store`, `WeakOsis`, `Close`, `MemStore`: `Net`, `Login`, or gone. osis runs on threads of its own.
- **Notifications** stay data, and are one record (kind, message, details, count, times, the things, actor and commit named) in place of a struct per kind.
- `register_schema`, `aspect_key`, `DynamicAspectKey` and the key traits: `Schema` and `AnyKey`, with no state in the node.

## What can no longer be done
1. See when a thing was made or last changed, unless the thing keeps history or the app wrote the time.
2. Be told whether a change came from this device, from another, or from something expiring, nor by whom: an app compares with what it knew, or reads the history. `osis watch` says `initial` or `changed`.
3. Replace a value whole so that what somebody else changed inside it at the same moment is lost.
4. Announce a node on networks a broadcast does not reach (name it to dial instead).
5. Run osis on an app's own async runtime, or its callbacks on the app's own thread.
6. Set how much one read may hold in memory (`osis --limit`).
7. As a client, learn the tid and the actor of the node that serves it.
8. Hear of a write that arrives late and old, without reading that part of the history again. `osis history --follow` shows what comes into the newest page; a watch per range of places, each read whole, would show late ones.
9. See in one call how each thing syncs: `osis status` walks what the node root reaches and asks of each. So a node that keeps a thing it may not read no longer sees what lies behind it, but for the word on everything.
10. Be told how many connected nodes take no more of a thing: whether one does.
11. Read again what this node wrote and nobody takes, as a message sent after its author was put out. A notification names the commit, and the text is gone for its writer (`osis-chat resend` went).
12. Go by when something reached this node. `osis-chat read --new` remembers what it has shown instead, one memory per store: two readers of one store share it, and a message behind the newest 512 shown is not told as new.
13. Undo from history, after a restart or in the CLI, on a thing that does not keep every aspect, or further back than it keeps: refused, where an older act might have been taken for the last (notes/undo.md). One aspect that is kept still goes.
14. Undo over several things at once in the CLI, and ask which commit it would take. `osis undo` takes a thing or one aspect; `osis history` shows the newest.
15. Filter the CLI's listing by author, kind or effect: each line says the author, whether it is in effect and what it reverts.

## Unsure
- **A `set` over a removal that ends**: what the removal hid shows again at its end, though the set lasts longer. Mending it means reading every held body of the aspect.
- **`in_effect`** stays: a revert of a commit that was overwritten in part shows at the aspects it wrote alone, so `reverts` in the history of one aspect does not tell it, and an undo there would pick the commit again. A page pays for it with a scan of what came after each commit.
- A part "not here": one whose blob is still to come. It turns on what the node holds, as an absent value read does until it arrives.
- Whether a retained copy goes once unheld, and what of one held from a thing its reader may not write.
- **`links` as `Link`s**, so that any reader of `kept_on` hands one on: the redeemer then dials the node that handed it on, which has to answer one it did not make (`HeldLink::here`).
- **Likely to move after the design pass**: `Taking`, `choose_side`, `forks`; `Purge`; `may_grant`, which becomes deputize; `history` on `Grant`.

## Stages
Each lands whole, callers moved, then the listing is read again. What is left, in order:
5. **Keys**: `Schema`, `AnyKey`. Acts that name a position in a value take `Path` (`Path::elem` for a set's element). What the code says of it (by reading):
   - A generated `Aspect<T>` is `Copy` and points at a static schema. One of a schema read at run time has to hold it, so it cannot be: a key kept in a variable is then cloned, a constant is not.
   - **Registering does more than type keys.** The store keeps the newest schema registered or written by for each aspect (`keep_schema` in osis-engine), and a revert's writes (`schema_of`), a snapshot's sweep and the references of large values go by it. A write teaches it too. So with `register_schema` gone, a node that never wrote an aspect reverts it untyped: judge first whether that differs.
   - A write through the client port is typed again at the node, by what is registered there (`Write::from_wire`).
   - `DynamicAspectKey` takes both kinds of call and is refused at commit. Its callers are the CLI, kit's form and text session, and most tests of `osis`.
6. **The node root's data**: clients, dial, settings, notifications. A lead for taking a client away by one act, not checked: its entry names the thing behind its actor, and `destroy` of that thing ends the actor everywhere (spec/actors.md §9), so a session that also asks whether the thing is there ends with it, and the entry left over means nothing. osis-undo reads `clients()` to tell a client's commits from the node's.
7. **Opening and errors**: `Net`, `Login`, `Store`, `Error`. Then the port's rows, the crate's documentation and terms.

# Today
The surface as it stands, by area. Each contract is its rustdoc. The rules it is judged by: notes/api-design.md. How it is built: notes/api-implementation.md. Each call's contract is its rustdoc (`core/osis/src`). Vocabulary is vision's and notes/terms.md: units, keys in use and compaction appear in nothing public.

- A role says who may; `sync` says where data goes. giving a role and sharing are separate concepts.
- No history is the default and unnamed. The costly choice is named for what it does (`RetentionEntry::purge_on_replace`).
- Internals live in doc-hidden `osis::internals`, for `inspect`, tests and benches, never for apps.

## Handle and lifecycle
- `close()` answers `Closed` once nothing of the node is left on any runtime, or `StillOpen` at once while other handles exist.
- Without a `runtime` everything local works, and calls that wait for another node fail `Network`. `Config::dial` is a list of nodes to try: never a filter, never stored.
- `node_root()` is the node root, a thing; `node_actor()` the node's actor; `author()` whom a handle writes as: the node's actor, or a client's own. There is no `me`: a person's is their account, which is a library's concept.

## Keys
- The API takes a typed key, never a bare name: a generated constant, or a `DynamicAspectKey` typed by a schema registered at run time. A write is checked against the writer's schema.
- **Value and signal keys differ at compile time** (notes/listeners.md, Key types).
- `osis::core` exports only what apps read and write by key. The rest is reached through calls.

## Reads
- `db.at(tid, key).get()`, `.path(p).get()`, `.path(p).stream()`. Values are plain snapshots.
- Every read returns `Result`: a node that cannot answer is `Network`, never a default. Deleted and never written are not told apart. A thing's mint admin is not exposed: it is history.
- **The read limit** bounds memory, not bytes of value (notes/decode-bounds.md). Past it a read is `TooLarge`: stream it, or read by path.
- `Reads` has every read and nothing else, and `Osis` derefs to it, so a read path that takes it cannot write.

## Writes
A `Write` gathers operations, and `commit()` makes one commit of them, of any size, or fails `Invalid` naming what clashed (durable beside ephemeral), before anything applies. It never splits. What a write says of one aspect (`purge_by`, `ends`, `purge_on_replace`, before the act) is that aspect's alone, over the thing's setting and the key's default.
- `set` makes the value equal, by a diff against what is stored, so an untouched field that differs is written back. It is for derived data and imports. It holds until the write ends, so what would end sooner is written again: a presence mark lasts by being set again.
- **`edit(&base, &new)`** writes only what the user changed since the app showed `base`: the rule for anything a user edits.
- A position inside a value (`path`) takes the same acts as the whole. One into a missing map entry creates it, so two first reactions both count.
- `create(admin, ends)` has no default admin, as where a thing lives decides its readers and its cost. The same write must hold the thing somewhere.
- **Roles are checked before signing**, so no write is made to be rejected elsewhere. `role_on` shares the rule.
- `db.destroy(tid)` destroys a thing: later writes are ignored, and it cannot be undone. It is a role commit (spec/history.md §11), so a call of its own, as `set_role` is.
- Reads inside a write see committed state only.

- **One write, one actor.** A write is by the actor that may make all of it: the best role, then the nearest to the node. `act_as` names another. Where nobody may make all, it is `Invalid` and says who may write which thing; naming one, in `act_as` or as a mint admin, whom this node does not act as is `NotActing`. What is written on the node root goes beside it.
- **Who wrote it**: `Commit::author` is the actor everybody sees, `Commit::behind` who wrote as it, one step in at a time, for those with a role behind it. "Is this mine" is asked of the account.

## Signals
A signal has no current value: it is fired, in the history of its aspect, and heard by `on_fire`. Ephemeral ones are best effort and held by nobody; give them a sequence number, as a node on several relays may see one twice. Editing one: notes/listeners.md, Signal edits.

## Commits
One `Commit` type for all that history shows or `on_fire` tells (notes/listeners.md, The commit). A commit shows its parts in the scope asked about alone, so a page costs what was asked for and not what else was written with it.
- **Delete for everyone** is a purge, judged by who may purge each write (spec/history.md §2). Purging a live value shows what it had replaced.
- **Undo and redo** are a library (notes/undo.md).

## Large values
Reads give whole values up to the limit; `stream()` holds a chunk at a time. Links never appear in values.

## Sharing and roles
Each call is one role commit made locally.
- What a node holds is a strong in some `holds.0`. A grant alone makes no node hold anything.
- `set_role` makes a grant what it is told, each field of it: giving, raising, lowering, revoking, leaving and ending a link are one act, and who may do it follows from who asks. It needs the other known here (`UnknownActor`; `knows` tells) and tells them nothing: hand them `locator(t)`. To change one field, read the grant and change that.
- `may_grant` is a flag, up to the actor's own role. To let someone add readers only: notes/permissions.md, May-grant.
- `Grant::history`: whether the actor reads what came before it. It has no default and is never taken back: making it `false` for one who was shown is `Invalid`.
- `core::GRANTS` holds who has which role, read and watched as any aspect. Absent is "not shown here", never "nobody".
- **A link is ended by taking its actor's role**, on the thing it leads to. Where its seed is not listed, this node cannot tell it from any other actor, and whoever still has its text may have let in an actor of their own by it.
- **A thing has grants, an actor acts**: a thing is named by a `Tid`, an actor by an `ActorId`, 43 characters of its own text form, so neither is taken for the other: by the compiler in Rust, and in the CLI by an error that says which call gives the actor. `make_actor(thing)` gives a thing one, `actors(thing)` names it, and grants go to it. A link is an actor too, and known by it (`LinkInfo::actor`). An actor's ID is the same to everybody, so it can be stored and handed on; the thing behind it is seen by those with a role there alone. A schema has no type for an actor: an aspect holding one is `blob`, and a library types its key itself. Rejected: showing a thing in place of its actor to those behind it. An app would store a tid that others cannot resolve, and leak the thing.
- **Links**: `make_link` gives one with a secret, `locator` one without, which reaches only where the redeemer may already read. A link is kept on a thing the caller names (`kept_on`), and what is redeemed is held from one (`held_from`), each written as whom this node writes it; so a person's go on their home, and each of their nodes lists and ends them. Whoever joins has a grant of their own. `redeem` returns once this node holds the role.
- **Addresses** carry the node's name for its actor (`url#key.name`), without which nobody answers there. A server granted sync is found by that.
- **Lowering and vouching**: a revoke is stamped at once, with what its writer had received, and nothing waits before it. Other nodes vouch unasked for what it left out; what reached nobody in time is lost, and a new grant brings none of it back. To keep more, wait until the thing is synced first, then revoke anyway. Rejected: a timeout or a sync inside the call, and backdating a revoke.

### The last admin
A call that would leave a thing with no admin is refused (`LeavesNoAdmin`) unless it says that is meant. It is an option, not a second call. No reader judges it, so two admins leaving at once can still leave a thing with none (spec/permissions.md §1.4).

### Forks
Settled per node, never as a data write. `forks()` lists the open ones, `choose_side` takes one for this node, or ends the fork for everybody where one of two parties takes the removal of itself, and a notification tells of each. With no side taken the thing is pending: every read or write of it, and of what is reached by its actor alone, fails `Pending`, its own error so an app can offer the choice. Whether the list should be data: issues/forks-in-the-api.md.

## Sync configuration and status
- An `Address` is a URL and a node's key. A node has one key wherever it listens, and `rotate_peer_address` changes it.
- At a `unix://` path the kernel admits only this user's processes, each acting as the node.
- **Futures** resolve on any runtime and take no timeout: the caller wraps and drops them.

## Errors
Engine errors become API errors in one place. Problems that are not the caller's error, peer-caused ones among them, are signals on the node root (notes/notifications.md), never errors.
- **A write's `Err` means it did not apply**, except `OutcomeUnknown`: it may have; read before repeating.
- A call of several steps (`set_role`, `remove_client`) may fail after its first ones landed. Its docs say so, and calling it again finishes it.
- **A failed durable write closes the node.** Later calls fail `Closed`; open the store again.
- `NoStore`, from `open`, is the one failure an app answers with `create`: nothing was ever there. A store missing a file, or damaged, is `Storage`, whose text names the file and what helps. `InUse` is apart: nothing is wrong with the store, so an app must not offer to replace it.

## Typed reads
Stored data never fails a typed read. An unknown case or a wrong type reads `None`, with a notification: one odd write by another must not fail a screen. Path reads get the good elements beside a bad one, and untyped reads always show what is stored.

## Attribution
The API reports only authorship it can verify, from the signed header of a commit held here. A value known only from a snapshot reports the snapshot, or nothing. To keep proof of every author, keep the aspect's history for ever.

## Footguns closed
Keep them closed. A form saved with `set` wipes what another node added (`edit`, path operations). A repeated message is lost to `set` (a log of events is a signal). A listener never ended, or a change missed before it began (a `Watch` ends as it drops, and begins with a call). A callback deadlocks (none runs under a lock). A commit per keystroke (the text session).

## Rejected shapes
- Everything `async`: local operations never wait, and every GUI would carry a runtime.
- An entity layer typing whole things: aspects belong to different schemas and apps.
- Reads that subscribe through an ambient context: hidden.
- `set` diffing against the app's last read: `edit` takes the base.
