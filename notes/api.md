# Rust API
> Summary: The public surface of the `osis` crate: the whole listing, what each item is for, the contracts that lie behind it, what an app cannot do, and what is unsure.

What it is judged by: notes/api-design.md. How it is built: notes/api-implementation.md. Each call's contract is its rustdoc (`core/osis/src`), and the crate's documentation begins with a whole program. What it asks of the model: issues/api-and-the-model.md. `tools/api_count.py` counts it.

## The listing
Each item names the statement of notes/api-design.md it follows from (**S1** to **S9**), or **F** and the footgun it closes.
```rust
// ---- a node
impl Osis {                                     // derefs to Reads; clones share the node
    fn create(dir, net: Option<Net>) -> Result<Osis>;             // F: open never makes one, as a mistyped path would
    fn open(dir, net: Option<Net>) -> Result<Osis>;               // NoStore: nothing there, so create
    fn in_memory(net: Option<Net>) -> Result<Osis>;
    async fn connect(login: &Login) -> Result<Osis>;              // S1: the same handle, its node elsewhere
    fn close(self);                                               // the node ends for every handle; its store is free
    fn addresses(&self) -> Result<Vec<Address>>;                  // where this node listens, to hand out
    fn rotate_peer_address(&self) -> Result<()>;                  // issues/api-and-the-model.md, 6
}
struct Net { listen: Vec<String>, dial: Vec<Address>, lan: bool } // S8: no default, as being seen on a network is asked for
enum Login { Store(PathBuf), Client { at: Address, secret: Secret } }

// ---- reading: every call here can be watched (S3)
impl Reads {
    fn actor(&self) -> ActorId;                                   // whom this handle acts as
    fn node_root(&self) -> Tid;
    fn at<T>(&self, thing: Tid, key: Aspect<T>) -> At<T>;         // S2
    fn aspects(&self, thing: Tid) -> Result<Vec<Ak>>;             // with a value, or a fire in history; empty: nothing here
    fn backlinks(&self, thing: Tid, on: Option<&Ak>, after: Option<&Backlink>, limit: usize) -> Result<Page<Backlink>>;
    fn history(&self, of: &Scope, from: Start, limit: usize) -> Result<Page<Commit>>;      // S7
    fn role(&self, thing: Tid) -> Result<Option<Role>>;           // what this handle may do now
    fn actors(&self, thing: Tid) -> Result<BTreeSet<ActorId>>;
    fn knows(&self, actor: ActorId) -> Result<bool>;              // can be given a role here
    fn links(&self) -> Result<Vec<Link>>;
    fn forks(&self) -> Result<(Vec<Vec<Taking>>, usize)>;
    fn status(&self, thing: Tid) -> Result<Status>;               // of it alone; the node root: of everything here
}
impl At<T> {
    fn get(&self) -> Result<Option<T>>;
    fn stream(&self) -> Result<Option<Stream>>;                   // Read + Seek, a string or blob of any size
    fn path<U>(&self, p: Path) -> At<U>;
}
struct Page<T> { items: Vec<T>, more: bool }
struct Backlink { thing: Tid, aspect: Ak, strong: bool }

// ---- watching (S3)
impl Osis {
    fn watch(&self, f: impl FnMut(&Watch) + Send + 'static) -> Watch;   // f is called soon, on osis's thread, then on each change
    fn settle(&self) -> Result<()>;               // F: a watch not yet called looks like one with nothing to say
    fn on_fire<T>(&self, thing: Tid, signal: Signal<T>, f: impl FnMut(Result<Commit>) + Send + 'static) -> Hearing;   // Err: some may have been missed
}
impl Watch { fn read<R>(&self, f: impl Fn(&Reads) -> R) -> R; }         // listens to what f read, all of one moment

// ---- writing (S4)
impl Osis { fn write(&self) -> Write; }
impl Write {
    fn act_as(&mut self, actor: ActorId);                         // a delta is by one actor, and everybody sees which
    fn create(&mut self, admin: ActorId, ends: Option<Time>) -> Result<Tid>;       // S8: who administers it
    fn at<K: Key>(&mut self, thing: Tid, key: K) -> WriteAt<K>;
    fn revert(&mut self, id: CommitId) -> Result<()>;             // a commit by itself; fails NotUndoable at once, so a write dropped asks
    fn commit(self) -> Result<Option<CommitId>>;                  // None: nothing to change
}
impl WriteAt<K> {                                                 // S2: said of this write alone, before the act
    fn purge_by(self, who: PurgeBy) -> Self;
    fn ends(self, at: Option<Time>) -> Self;
    fn purge_on_replace(self, on: bool) -> Self;
    fn purge(self, what: Purge) -> Result<()>;
}
impl WriteAt<Aspect<T>> {                                         // S5
    fn path<U>(self, p: Path) -> WriteAt<Aspect<U>>;
    fn set(self, v: &T) -> Result<()>;
    fn edit(self, base: &T, new: &T) -> Result<()>;               // F: set undoes what others changed meanwhile
    fn remove(self) -> Result<()>;
    fn add<U>(self, element: &U) -> Result<()>;                   // to a set, unread
    fn splice(self, at: Range<usize>, with: &T) -> Result<()>;    // in a list or text, unread
    fn move_range(self, from: Range<usize>, to: usize) -> Result<()>;       // a move is no delete and insert
}
impl WriteAt<Signal<T>> {
    fn fire(self, v: &T) -> Result<()>;
    fn replace(self, fire: CommitId, v: &T) -> Result<()>;        // issues/api-and-the-model.md, 1
}
enum Purge { All, Commit(CommitId) }

// ---- commits (S7)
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

// ---- roles and sharing: acts that are commits of their own (S4)
impl Osis {
    fn set_role(&self, thing: Tid, actor: ActorId, grant: Option<Grant>, o: RoleOpts) -> Result<()>;   // S5
    fn make_actor(&self, thing: Tid) -> Result<ActorId>;
    fn destroy(&self, thing: Tid) -> Result<()>;
    fn make_link(&self, to: Tid, role: Role, kept_on: Tid, o: LinkOpts) -> Result<Link>;
    fn locator(&self, of: Tid) -> Result<Link>;
    async fn redeem(&self, link: &Link, held_from: Tid) -> Result<Tid>;    // S6
    fn choose_side(&self, taking: &Taking) -> Result<()>;
}
struct Grant { role: Role, may_grant: bool, history: bool }       // S8, no default: showing history is never undone
struct RoleOpts { keep_copy: Option<bool>, leave_adminless: bool }
struct LinkOpts { until: Option<Time>, single_use: bool }
impl Link { fn target(&self) -> Tid; fn actor(&self) -> Option<ActorId>; fn opts(&self) -> LinkOpts; }
struct Taking { commit: CommitId, thing: Option<Tid>, author: ActorId, from: Option<ActorId>, stands: bool, roles: Vec<(ActorId, Role)> }
struct Status { connected: bool, state: SyncState, full: bool }
enum SyncState { Synced, Syncing, NotConnected, Stranded(BTreeSet<ActorId>) }
impl Secret { fn random() -> Secret; fn hash(&self) -> [u8; 32]; }      // Display and FromStr: its text

// ---- keys and schemas
Aspect<T>, Signal<T>                                              // generated constants; values of a schema read at run time
impl Schema { fn parse(name: &str, source: &str) -> Result<Schema>; fn key(&self, ak: &Ak) -> Option<AnyKey>; }   // osis's own aspects too
enum AnyKey { Aspect(Aspect<Value>), Signal(Signal<Value>) }
impl AnyKey { fn untyped(ak: &Ak) -> AnyKey; fn value_type(&self) -> Option<Type>; }   // untyped: by no schema, as it is stored
impl Type { fn name(&self) -> String; fn shape(&self) -> Shape; fn at(&self, path: &Path) -> Option<Type>; }

// ---- errors: one for each thing a program does differently (S7)
enum Error { UnknownThing(Tid), UnknownActor(ActorId), Permission { thing: Tid, needs: Role }, Pending(Tid), LeavesNoAdmin(Tid),
             NotUndoable, TooLarge, Invalid(String), Network(String), OutcomeUnknown, NoStore, InUse, Storage(String), Closed }
```
**Plain values**: `Tid`, `ActorId` (`PUBLIC`), `Ak`, `Time`, `Role`, `Value`, `ValueMap`, `ValueSet`, `Float`, `Ref`, `Strong`, `Weak`, `Path`, `Step`, `p!`, `PurgeBy`, `Address`, `CommitId`, `Place`, `Shape` with `Field` and `Case`, and `Codec`, which generated types implement. Each that has a text form has it by `Display` and `FromStr`.

**Core's own aspects** (`osis::core`), read, watched and where allowed written as any (S2): `NAME`, `BODY`, `TAG`, `HOLDS`, `RETENTION`; `GRANTS` (who holds which role; absent where this node is not shown it; changed by `set_role` alone); and on the node root `SETTINGS`, `DIAL_ON`, `CLIENTS`, `NOTIFICATION`. What only tools touch (`created.0`, `caps^.0`, `dial.0`) is reached by its name through core's schema.

## Why each
What the listing does not say beside an item:

| item | why |
|---|---|
| `connect`, `Login` | one API wherever the node is (S1), so a command line or a second program needs no other |
| `addresses` | the one thing a `Net` does not know: the port it was given |
| `at`, `get`, `stream`, `path` | S2. `stream` reaches what is past memory, `path` is a cost and a watch of its own |
| `aspects`, `backlinks` | what a tool that knows no schema goes by, and the reference graph backwards |
| `role`, `actors`, `status`, `links`, `forks` | S2: no aspect holds the answer |
| `knows` | S3: what is waited for before giving a stranger a role |
| `set`, `remove`, `add`, `splice` | S5; the last two on what was not read |
| `purge_by`, `ends`, `purge_on_replace` | baked into one delta, over the thing's setting |
| `make_link`, `locator`, `redeem` | a role for somebody not known; where a thing is found |
| `LinkOpts`, `RoleOpts` | each says what the model lets a link or a revoke be, and harmless left out, but `leave_adminless`, which is refused when left out (S8) |
| `Status::connected`, `full` | why nothing moves: nobody is there, or somebody takes no more |
| `Page::more` | F: a page may end early, so its length says nothing |
| `Part::edited` | that a message was changed, which its reader is to see |
| `Shape`, `Field`, `Case` | the types a schema can say, for a form or a command line; those that read alike are one |
| the cases of `Error` | each is acted on differently, as its doc says: wait, ask somebody, ask the user, read otherwise, retry, open again |

## The contracts behind it
**A node**
- A `close` takes the node from under every other handle, as an app that closes wants the store free and cannot know who still has a clone.
- **Any program may use a node another program of the user has open** (`Login::Store`; why with no option: notes/client-port.md §1). A node with no network serves none.
- **A client** is the same handle and does all a node does, but that its actor is given no role, link, fork or address of the node's own. It is an entry of `CLIENTS` and a thing made for it, in three commits. The thing comes first and lets nobody in, so one cut short does no harm; the client is granted what it may do last. Destroying the thing shuts it out at once, by one commit, whatever becomes of the entry.
- **Whoever has admin on a node root has the node**: an entry of `CLIENTS` makes it act as an actor, and `DIAL_ON` tells the readers of a thing where it is. So nobody is given that, and nothing there is steered by another node. What another may steer is on the thing `SETTINGS` names, an account's, by its admins alone: this node's limits on what it stores for others (`caps^.0`). One who turns hostile can make it refuse what it would keep for others, or fill its disk with that. They can also revoke the node.

**Reading**
- A node that cannot answer is an error, never a default. Deleted and never written are not told apart.
- Stored data never fails a typed read. An unknown case or a wrong type reads `None`, with a notification: one odd write by another must not fail a screen. Path reads get the good elements beside a bad one, and untyped reads show what is stored.
- A read holds a bounded amount in memory (notes/decode-bounds.md), and past it is `TooLarge`.
- `Reads` has every read and nothing else, and `Osis` derefs to it, so a read path that takes it cannot write.

**Writing**
- **One write, one actor.** A write is by the actor that may make all of it: the best role, then the nearest to the node. Where nobody may make all, it is `Invalid` and says who may write which thing. What is written on the node root goes beside it.
- Roles are checked before signing, so no write is made to be rejected elsewhere. Reads meanwhile see committed state only.
- `set` holds until the write ends, so what would end sooner is written again: a presence mark lasts by being set again.
- A position into a missing map entry creates it, so two first reactions both count.

**Commits**
- Authorship shown is verified, from the signed header of a commit held here. To keep proof of every author, keep the aspect's history for ever.
- `Commit::author` is the actor everybody sees, `behind` who wrote as it, one step in at a time, for those with a role behind it. "Is this mine" is asked of the account.
- A commit shows its parts in the scope asked about alone, so a page costs what was asked for. A page is at most so many: `more` says to go on past its last.
- **Delete for everyone** is a purge, judged by who may purge each write (spec/history.md §2). Purging a live value shows what it had replaced.
- A write marked `purge_on_replace` is in history while it stands, and gone from every node once replaced.
- Ephemeral fires are best effort and held by nobody; give them a sequence number, as a node on several relays may see one twice. Undo and redo are a library (notes/undo.md).

**Roles**
- What a node holds is a strong in some `HOLDS` or other value. A grant alone makes no node hold anything.
- To give a role the other has to be known here, and is told nothing: hand them `locator(t)`. To change one field of a grant, read it and change that.
- `may_grant` is a flag, up to the actor's own role. To let someone add readers only: notes/permissions.md, May-grant.
- **A thing has grants, an actor acts.** An actor's ID is the same to everybody, so it can be stored and handed on; the thing behind it is seen by those with a role there alone. A schema has no type for an actor: an aspect holding one is `blob`, and a library types its key itself. Showing a thing in place of its actor would have an app store a tid that others cannot resolve, and leak the thing.
- **A link is an actor too**, ended by taking its role. It is kept on a thing the caller names, and what is redeemed is held from one, each written as whom this node writes it; so a person's go on their home, and each of their nodes lists, shows again and ends them. Whoever joins has a grant of their own. Where its seed is not listed a node cannot tell a link from any other actor, and whoever still has its text may have let in an actor of their own by it.
- **Lowering and vouching**: a revoke is stamped at once, with what its writer had received, and nothing waits before it. Other nodes vouch unasked for what it left out; what reached nobody in time is lost, and a new grant brings none of it back. To keep more, wait until the thing is synced first, then revoke anyway.
- **The last admin**: no reader judges `leave_adminless`, so two admins leaving at once can still leave a thing with none (spec/permissions.md §1.4).
- **A kept copy** after a revoke is a thing read with no role there. It goes once nothing holds it, as any thing (spec/keys.md §13).
- **Forks** are settled per node, never as a data write (issues/forks-in-the-api.md).

**Errors**
- Engine errors become API errors in one place. What is not the caller's error, peer-caused ones among them, is a signal on the node root (notes/notifications.md).
- A write's `Err` means it did not apply, except `OutcomeUnknown`. `set_role` may fail after its first steps landed: calling it again finishes it.
- A failed durable write closes the node.

## What an app cannot do
What the statements leave out, and the way round it where there is one. What is wanted and not built: issues/api-deferred.md.
1. See when a thing was made or last changed, unless the thing keeps history or the app wrote the time.
2. Be told whether a change came from this device, from another, or from something expiring, nor by whom: an app compares with what it knew, or reads the history. `osis watch` says `initial` or `changed`.
3. Replace a value whole so that what somebody else changed inside it at the same moment is lost.
4. Announce a node on networks a broadcast does not reach (name it to dial instead).
5. Run osis on an app's own async runtime, or its callbacks on the app's own thread.
6. Set how much one read may hold in memory.
7. As a client, learn the actor of the node that serves it.
8. Hear of a write that arrives late and old, without reading that part of the history again. `osis history --follow` shows what comes into the newest page; a watch per range of places, each read whole, would show late ones.
9. See in one call how each thing syncs: `osis status` walks what the node root reaches and asks of each. So a node that keeps a thing it may not read does not see what lies behind it, but for the word on everything.
10. Be told how many connected nodes take no more of a thing: whether one does.
11. Read again what this node wrote and nobody takes, as a message sent after its author was put out. A notification names the commit, and the text is gone for its writer.
12. Go by when something reached this node. `osis-chat read --new` remembers what it has shown instead, one memory per store: two readers of one store share it, and a message behind the newest 512 shown is not told as new.
13. Undo from history, after a restart or in the CLI, where it cannot be told that the act found was the last: on a thing that does not keep every aspect, further back than it keeps, or where somebody else wrote twice at one place since (notes/undo.md). One aspect that is kept and that nobody else wrote still goes.
14. Make a client by one call: an app writes its thing, its actor and its entry.
15. Change where a node listens while it is open: it is opened again.
16. Hold a handle that does not keep its node open: whoever means the node to end calls `close`.
17. Tell a value that is not of its type from any other wrong argument, but by the text.
18. See in a schema read at run time whether what several write at once is added up (`counter`) or the largest taken: it reads as the number it is.
19. Come from an actor to the thing it is the actor of, but by asking `actors` of every thing held, which finds it only where this node reads that thing. Nobody can be shown who in the end can read a thing: its grants name actors, and who is behind one is seen there alone. Nor does an actor's ID say whether it is a person, a node or a link. An app shows the actors, each by its profile where it has one (issues/api-and-the-model.md, 8).
20. See by which link somebody joined: each has a grant of their own.
21. Stop a thing being an actor and keep the thing: each role its actor has is taken from it, or the thing is destroyed.
22. Give a role to somebody never met by a text that holds their keys: they redeem a link.
23. Make a thing, its actor and what that one administers in one commit. Cut short between, the thing is there and nobody acts by it yet.
24. Say that something ends so long from now by the node's clock, or ask for its time. A program counts by its own, and where a client's clock is behind its node's, an end soon is refused as past.
25. Be told why a commit cannot be taken back (not kept, or overwritten since), which purge took a part, or which commits revert one, but by looking through the newer.
26. Choose the socket by which the user's other programs use a node (`osis serve --listen unix://…`), or have a networked node without one.
27. Tell by a case why data of another node was refused: the notification's text says it.

## Unsure
- **A `set` over a removal that ends**: what the removal hid shows again at its end, though the set lasts longer. Mending it means reading every held body of the aspect.
- **`in_effect`** stays: a revert of a commit that was overwritten in part shows at the aspects it wrote alone, so `reverts` in the history of one aspect does not tell it, and an undo there would pick the commit again. A page pays for it with a scan of what came after each commit.
- A part "not here": one whose blob is still to come. It turns on what the node holds, as an absent value read does until it arrives.
- **Likely to move after the design pass**: `Taking`, `choose_side`, `forks`; `Purge`; `may_grant`, which becomes deputize; `history` on `Grant`.

## Rejected shapes
- Everything `async`: local operations never wait, and every GUI would carry a runtime.
- An entity layer typing whole things: aspects belong to different schemas and apps.
- Reads that subscribe through an ambient context: hidden.
- `set` diffing against the app's last read: `edit` takes the base.
- A store named by an enum of a directory or memory: memory can only be made, never opened.
- `open` that uses another program's node where the store is in use: such a handle fails when that program ends, so a program chooses it.
- A timeout or a sync inside a revoke, and backdating one.
