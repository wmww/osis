# Opaque actors: the plan above the engine
> Summary: How sync, the wire messages, the API, accounts, links, chat and the tools are brought to notes/opaque-actors.md: one identity per connection, what is shared on it, the API's shape, accounts with a home, what each crate loses and in what order, what is needed of the engine, which tests go. Deleted once built.

X is this node, N its node root, I an actor it shows, J one a peer shows, F the actor of an account A, G that of a realm O, T a thing.

## 1. Connections
**Principle: each side of a connection is one actor, and what is said there is what those two actors know of each other.** The rules: spec/sync-opens.md §2-§4 (*sides* there is the common set here).

The node name stays only while it is this small. Where building it asks for a rule of its own beyond spec/sync-opens.md §2, stop and tell the coordinator: one actor per connection, the peer known by its transport key, would do for now.

- **Common**: what I and J share. Start from {I} on one side and {J} on the other. A thing on which some actor of each side has read is common, and *its* actors then join both sides. Least set. T is shared where both sides have a role on it. Both ends compute the same from grants both see, so nothing shared or refused tells of an actor behind another. Two nodes of A meet as their node roots and share all that A, and the realms it is in, lead to: one connection. An outsider on T meets F and shares only what grants F.
- **Whom X shows J** (`meets_as`): each of its actors granted on a thing that J is granted on, but those that join the common set of another. So N shows only to who has a role on a thing N is granted on. Mostly one. Two where J is on one thing with F and on another with G, and does not read O.
- **Names**: X has a **node name** for each of its actors, `kdf("node name", N's seed, tid)`, 32 bytes. It stands in dial entries and links beside the transport key and URLs. Knowing it is knowing that this actor is found there. The transport key stays one per node: with the URL it is the network address, the clue Tess finds bearable. A key per name can come later and changes no rule here.

### Messages (in place of Prove, Proved)
```
Seek  [32, id, [tag*]]            -> Found [33, id, Opt([tag, proof])]
Prove [36, id, name, proof]       -> Ok | Error
tag   := BLAKE3(key = name, "seek" || listener key || dialer challenge || listener challenge)
proof := [actor, [key_id+], [sig+]]
```
1. The dialer seeks the names it knows at that address. A listener with none of them says so, and the dialer closes: neither has shown anything.
2. The listener shows the actor of the first name it has. Who knows the name knows the actor already.
3. The dialer checks the proof (by keys it lacks or knows replaced: it shows nobody until J's key unit has gone to whoever lacks it) and shows one of `meets_as(J)` not connected there yet, or for a link its L, for a locator the joiner's actor. It gives its own name for that actor, which finds records and pairs, and proves nothing.
4. Records, then the shared set, as today. A side never shows a second actor. It proves the same one again when its keys change.

- **A proof is by the read keys** of every current set held: no more is ever needed to be served, and a higher key would show who may write. No creation record goes with it: each side always names its own actor's key unit, and a proof by keys not held yet is checked when that comes.
- **One per pair**: a pair is (I, J, J's node name). Records are found by it.
- **Several to one node** cost a handshake and two proofs each (about 27 KB), a record, and every push twice for a unit shared on both. X knows by the transport key which of its own dials reach one node; a listener is never told.
- What else assumes one per node today: `Dials::{pairs, of_node}`, `Src::node`, `Up::node` (readers counted by node: now by source), dropping a node's other records, `max_peers` (counts connections: now addresses). A pass waits for each source, so for such a node twice, at no cost.

### Dialing
- A candidate is a transport key with its addresses, and now the names known there. It is due while some name has an actor of `meets_as` not connected, or its J is not known.
- **Dial entries**: `dial.0` is a map from node name to key and URLs. `publish_dial` puts on each thing the name of the actor X writes that thing as: N's on A, F's on the profile, G's on a realm's. No entry says whose it is, so silent point 4 of the engine's plan goes.
- **Configured addresses** give an address to a key known from an entry or a link. One whose key nobody named seeks every name known.
- **LAN**: the announcement and its key per join stay. The dialer seeks all names it knows, so strangers learn that somebody is there and roughly how many it knows.
- **Relays** know transport keys, no names, so learn no actor. Nothing changes for them.
- **Wanted things** are asked for only where an actor of X's side of the common set has a role on a thing whose strong names it, or for whom it is redeemed. Today every peer is asked.

## 2. What a peer is served
- Its role on T: the best of T's grants to an actor of its side. The level proved is always read, so there is no level to compare.
- **Key units** are named to a peer beside T, for each actor T grants, one step, and each side's own. Beside a wanted thing only in answer, as today. *Not* to whoever names one: an answer would tell that this node deals with that actor. The walk over actors of actors (`open_on`, `reaches`), `Naming::{on, acts}` as walks, and most of *Answering* go.
- **One whose keys were replaced** is given the key unit of the actor it shows, where it would be served were they current. So a node back after a succession gets the new seeds from anybody who knows the actor.
- **A granter has the key unit** of every actor on a thing it reads. A contact is one: its actor is on its profile, and the joiner on ours. There is no other way to be granted something: a tid alone gives `UnknownThing`.
- Ended, Show and Passing it on stay, on common things. An end inside an actor is told by the causes in its succession, not by Ended.

## 3. Blind stores
- **A stamp** is by an actor with write on the unit's thing, by a write key current at the store: of any rival, as a store takes no side. One taken stays good.
- **A delete** needs a key of every current set, or the keys that stamped the entry. It is signed only by an actor of the signer's side of the common set.
- **An old stamp** met after the succession is not taken: a writer that judges the entry needed stamps it anew. With no writer about, the entry waits at who has it.
- **Worded later**: a store never judges content commits by their author. Once a word counts at a writer, the commit is must-hold there and gets that writer's stamp. No rule of its own.
- A store learns the actors on a thing and which of them stamped, no longer which node.

## 4. The API
**Principle: a thing has grants, an actor acts, and each has its own tid.** An actor's tid is the same to everybody, so it can be stored, compared and handed on. Reading a thing in place of its actor (or showing one for the other to those behind it) was tried on paper: an app would store a tid that others cannot resolve, and leak the thing.

- `Write::create_actor` and `set_actor` become `Osis::make_actor(thing) -> Tid`, a role commit as `grant`. `ReadOnly::actors(thing) -> BTreeSet<Tid>`: the actors of `thing`, mostly one.
- `grant(target, actor: Tid, ..)`, `create(admin: Tid)`, `set_role`, `leave`: an actor's tid. A thing that is none is `NotActor`, whose text names its actor. `Tid::PUBLIC` is the public.
- `grants(thing) -> BTreeMap<Tid, Grant>` is all there is to see, and `set_role` changes that one grant.
- `act_as(actor)`: the actor this write is made as. Left out: the one that may make the whole write, the best role first, then the nearest to the node (the engine's plan takes the least tid, which would sign as a group at random). Where none may, `Invalid`: use two writes.
- `Stamp::author` is the actor the thing knows. New `Stamp::behind: Vec<Tid>`: who wrote it behind that actor, one step in at a time, as far as this node may see. Without it nobody in a group could be told apart. Undo goes over what this node made.
- `node()` stays. `author()` is only a client's actor or the node root: apps that ask "is this mine" ask the account.
- **Forks**: one list. `Taking` says what it did: `Role(actor)`, `Destroyed`, `Keys` (a succession, `thing` its actor). A hidden role commit that matters stands beside the succession that hides it: choosing the one takes it, the other reads without it. `choose_side` as it is.
- `make_link(target, role, keeper, opts)`: kept on `keeper`, minted as whom this node writes it. `redeem(link, holder)`: joins as whom this node writes `holder`, held from there. `LinkId` is L's tid.
- `add_client` returns the client's actor; its thing stays inside.
- **Gone**: `Actor`, `KeyActor`, `Grantee`, `ActorKind`, `ActorRole`, `actors` as a walk, `set_actor`, port rows 22 and 35 as they were.

## 5. Accounts
One commit is by one actor, N acts on A and F on what the person makes. So holding a new thing from A would take two commits. Hence:
- **An account is three things**: A, whose grants are its nodes, with settings, dial entries and F's seeds; F; and a **home** H, minted with F and held from A. What the person makes is minted with F and held from H, one commit as F. A blind store of H sees F, never the nodes. A realm is the same: O with its members, G, a home. `Realm::{thing, actor, home}`.
- **Making one**: H's strong is written on A first, then H is minted (two `Write`s open at once); a crash between is finished by calling again.
- **Pairing**: as today with both texts, the link to an empty thing straight on it, no K. The pairer grants N' on A and seals F's seeds to it in one go. N' can act as F everywhere at once, nobody else online, and no other thing is written.
- **Revoking**: one role commit on A and F's succession, then the successions of the realms and clients F leads to, at once. `dial.0` of A and of the profile is cleared: each node left puts its entry back unasked, as none can tell whose an entry is.
- **Contacts**: a link to the profile, joined by F'. Each side then has the other's key unit. A contact learns F, the profile, the addresses and number of nodes, and when F's keys change; never N or A.
- `profile`, `contacts`, collections and look move to H. `settings^.0` names A. `me` is F, `home` H.

## 6. Links, chat, cli, kit
- **Links**: `life.rs` loses the joiner's leave; `redeem.rs` keys its rows by L. Revoking a joiner whose link still works ends the link in the same commit, as today. Lost: who joined by which link is told only to those who read T's role commits, not listed; ending all joiners takes a revoke each; to all but the sharer a link looks like any actor.
- **Chat**: `create` takes a realm. `relay` is one grant. Who sent a message is `author`, and `behind` within a group.
- **cli**: `actors` lists a thing's own actors; `grants` the rest. A key actor's text goes. Aliases `me`, `home`, `node`.
- **kit**: "who can see this" goes over `grants`, and into a realm only where this account reads it.

## 7. Order
1. Delete (done, read only by a parser, as the engine does not compile): the walks and kinds of `core/osis`, their users in cli and chat, the joiner's leave in `core/sync`, their tests. Kit and libs/account still use them.
2. `core/proto` (done, tested): Seek, Found, Prove; its §11.2 of spec/wire.md; `node_name`, `seek_tag` in osis-crypto.
3. The sync specs (done): spec/sync-opens.md, sync-store.md, sync-status.md §2, sync-transport.md. Where they and this plan differ, they are right. Left to whoever owns the files: `dial.0` keyed by node name (spec/sync-set.md §1, data-model.md §9), a name in a link's `peer` (spec/wire.md §10), *Wanted* and *To be waited for* by sides (spec/sync-set.md §2-§3), spec/sync.md's words, spec/links.md.
4. `core/sync`: the lib is on actors and runs. Its state:
   - **Where things are**: the exchange, both sides and records in `opens` (`opens/holds.rs`: `Shown` to `Seen`, for connections and for records away); dials per (transport key, name) with the names where nobody is left to show (`Opens::lacks`, `Dials::cover`); links by L, with whom each name is asked as (`Redemptions::asks_as`).
   - **Tests off** (core/sync/tests/it/main.rs): forks, grants, permissions, growth; harness/bent.rs with bent; the ears.
   - **Not finished in 15 minutes**: `rest::a_change_ends_and_leaves_a_node_at_rest`. It may go round without end: look first. `writes::one_change_costs_the_same_whatever_is_held` is red and slow.
   - **Red, given to the engine**: `stories::a_node_back_after_several_successions_acts_again` (the vouches of one succession fall at the next); `links::a_link_ends_at_its_end_date`, `links::a_held_join_forgets_the_link_and_k_stays_synced` (the join, signed by L, is told invalid once L is revoked).
   - **Red by an open rule**: `holding::a_self_revoke_made_cut_off_reaches_the_reader_once_back`. Two that meet by T alone: once a role of either there has ended, spec/sync-opens.md §2 Whom to show gives neither anybody to show, so the end is told to nobody. Where a record of the pair shared T, both are told (`opens::two_that_end_each_others_roles_are_both_told`). To show whoever T's grants name, ended or not, would mend it, but would show one revoked an actor granted later.
   - **Red, untraced**: `stories::a_blind_store_carries_a_revoke_and_what_is_vouched_for_after` (a node reads an older value in place of the vouched one: it may be a hole) and `hostile::a_store_refuses_the_stamp_of_one_revoked` (a reader does not read what the revoked one wrote in time), perhaps of one cause; `holding::{a_blind_stores_naming_founds.., a_thing_left_by_one_view..}`, `links::{a_joined_links_peers.., a_link_text_never_moves.., an_ended_link.., a_single_use_race_flipped..}` (two), `again::a_revoke_after_a_restart..`, `pieces::{a_reused_chunk.., a_rotation_opens..}`, `retention::{a_peer_that_never_stops.., one_granted_write_without_history..}`, `rest::writers_of_a_ring..`, `rotation::a_revoked_device_costs..`, `served::a_revoke_in_pages..`, `silent::a_connection_goes_quiet`. `writes::letting_go_reads_what_goes` was red in two runs and green in the last, nothing of its own changed. In some the port of the test may be wrong, not the code.
   - **Left**: these; the files off, each brought over or dropped by name; two accounts on one node met by one peer; one revoked who goes on making things up; the ears. The source is longer than main's, most of it in `opens` and `driver/dials.rs`: look there for what can go. notes/sync-opens.md, sync-driver.md, sync-test-harness.md and sync.md still tell of permissions units and proofs by session.
5. `core/osis` and `libs/account` are on actors. Left: `libs/chat`, cli and cli/chat, core/bench, then kit and app. Their state:
   - **core/osis**: the lib as §4 says, but: `Taking::took` has no destruction, as the engine lists none; an address carries the node's name for its node root (`url#key.name`); `clients^.0` names the thing behind each client's actor.
   - **Its tests**: 267 of 279 pass, without the two of `minting.rs` (cost at n and 10n), of which the one with the home has not ended in any run. Red: eleven of `promises` and `sharing::one_gives_way_for_the_organization_they_act_by` (an actor's giving way does not take it out). Six of the eleven are forks: two who revoke each other do not hear of it from each other, though in the world they share two homes as the same actors; traced for the first (`a_node_holding_both_lowerings_at_once_holds_the_thing_pending`), guessed for the rest. The other five are untraced: `a_locator_of_a_held_thing_asks_its_peers` may only want its count changed (one connection per pair); two who come back by a locator or a link do not reach their peers; a writer lowered while away reads on; `Stranded` is told with nobody named.
   - **libs/account**: an account, its actor, a home. 18 of its 19 tests pass. Red: `stories::a_blind_store_carries_between_nodes_that_never_meet`, a commit worded after a revoke is deleted from the store by a node that lacked it.
   - **Chat**: `create` takes a `Realm` (chat then depends on osis-account); its tests still call `relay`, gone: a server gets sync on the chat by a grant, and is found by its address.
   - **cli**: `me` is `Account::actor`, `home` `Account::home`; `create` holds from the home; `--dial` takes the named address; `forks` and `choose-side` by `Took`; a client by its actor.
   - **Notes left**: chat.md, cli.md, terms.md (thing actor, key actor, path, a link's thing), client-port.md, tags.md.

## Needed of the engine
```rust
// who this node is, moves are memos
fn names(&self) -> Vec<(Tid, [u8; 32])>;                      // N, each actor it signs for at read, each L
fn shows(&self, own: &Tid) -> Option<Signer>;                 // its read keys, every current set held
fn meets_as(&self, peer: &Tid) -> BTreeSet<Tid>;
fn common(&self, own: &Tid, peer: &Tid) -> (Roles, Roles);    // both sides, each actor with the most it gives
fn wanted_for(&self, t: &Tid) -> BTreeSet<Tid>;               // actors with a role on what names it by a strong
// a peer
fn keys_named(&self, by: &SignedBy) -> Option<Vec<ActorKey>>; // any key the actor has or had
fn current(&self, by: &SignedBy, level: Role, on: &Tid) -> bool; // every rival, or any where `on` is kept blind
fn served(&self, t: &Tid) -> Roles;                           // direct grants; Roles = BTreeMap<By, Role>, By over Tid
fn may_stamp(&self, t: &Tid, by: &SignedBy) -> bool;
fn may_delete(&self, t: &Tid, by: &SignedBy, stamp: Option<&SignedBy>) -> bool;
fn signs_on(&self, t: &Tid, among: Option<&Roles>) -> Option<Signer>;
fn dial_peers(&mut self, s: &Unit) -> Result<Arc<Vec<DialHint>>>;
// the API
fn make_actor(&mut self, thing: &Tid) -> Result<Tid>;
fn actors(&self, thing: &Tid) -> BTreeSet<Tid>;
fn made_by(&self, c: &CommitId) -> Vec<Tid>;                  // author first, then one step in at a time
fn made_here(&self, c: &CommitId) -> bool;                    // for undo
fn forks(&self, max: usize) -> ..;                            // + successions and what they hide
struct HeldLink { actor: Tid, target: Tid, until: Option<Time>, single_use: bool }  // end_link(&actor), link_end_due(&actor)
// lower(thing, actor): ends the link the actor joined by, where that still works, in the same commit
```
Of the formats: `DialHint` and a link's `peer` with a name, `dial.0` keyed by it.

## What it costs
All of it is approved, and Tess is told.
1. **Home cannot be the account** (Accounts). notes/accounts.md says the contrary today.
2. **A `Write` over things of two identities is refused.** Today it is one commit, by Tess's rule (`the_owners_rule_one_write_through_different_actors_is_one_commit`).
3. **Within a group, an edit or a purge by the author** is anybody's who may act as the group. No rule mends it.
4. **Two nodes that know no common name do not meet**: one of O and an outsider who only knows F's, with T granted to G. The locator or link that told the outsider of T carries G's name, which mends it where one was used.
5. **Whoever reads a profile sees its other contacts**, as the grants on a thing are seen by its readers. Today too; hiding nodes does not hide friends.
6. **The clock** in Hello and Ping is the same on all of a node's connections: a clue as the address is.

## Tests
- **Go**: `sharing.rs` (key actor's text, ways, a link's thing, the owner's rule), `sync.rs` (*an actor's kind*, *a locator of a followed actor*), `promises.rs` (*the least of each chain*, *a node root is shared*); core/sync `reach.rs`, the parts of `opens.rs`, `grants.rs` and `permissions.rs` about actors of actors and Answering, `links.rs` about K.
- **Rewritten on new types**: `opens.rs` over a table of `common`, `driver.rs` (dials by name), `session.rs`, `store.rs` and `writer_deletes.rs`, `links.rs`, all of libs/account.
- **Stay**: streams, read, status, leave, retention, pieces, the port, text, watch, listing, the world of `promises.rs`, whose nodes stay bare node roots.
- **End to end**, in libs/account over `ManualNet`, one world each: an account of two nodes and an outsider on a shared thing, where the outsider's store and every frame it got are searched for the node roots, A and H; a node revoked with only the revoker up, that reads and writes nothing new anywhere, and the outsider reads on; a blind store carrying a write, a revoke and a commit worded after it between nodes never up together; a group and an outsider; two accounts on one node met by one peer, no frame tying them.
