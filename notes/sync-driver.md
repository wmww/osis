# Sync: driver and sessions
> Summary: osis-sync's `driver` and `session`: the one step with no I/O, its two clocks, the duties sync drives in the engine, what fails a step, dialing, the links, per-connection sessions and their stall clock.

**Principle**: all of sync is one step. Inputs go in, every module settles until none acts, and outputs are carried out in one place (`apply`). Nothing reaches sync but inputs; what the engine changed reaches it through the memos it moved.

## The step
`Node::handle(input) -> Vec<Out>`: route the input to its module, settle that, let the engine write what it owes at the input's end, settle every module until none acted, decide dials and closes, then send.
- **Order within a round** matters in three places: leave first, as all others follow what it writes; read before opens, so a write is logged before the opens it ends; opens before the modules that send.
- **One step, one commit**: what a step writes, in the engine's store and sync's, is staged and lands once at its end, before any output is carried out (notes/local-store.md, Landing). A failed step lands nothing.
- **It ends** because "acted" means only that a value another module reads has moved. Two modules undoing each other would loop for ever: debug builds panic (`Node::settle_bound`).
- After the app writes, the handle calls `handle(Wrote)`.

## Two clocks
Every wait kept in memory runs on the monotonic clock. The wall clock only stamps, judges stamped values, and dates what a restart keeps. A wall clock that jumps therefore fires nothing.

## Duties
Engine work that sync drives is in the `life` module, one effect per kind: role duties, lost access, leaves of a link's joiner, ending a link. Until a due rotation ran, sealing is refused, so a write made earlier waits for it.

## Failures
- **A failed durable write, or a failed step, closes the node** (notes/local-store.md, Failed writes). That step sends nothing: a frame might tell of what the failure undid. Peers see a dropped connection, which every rule survives.
- **A peer must never close the node.** Each engine call says how its refusal is taken (`types::FromEngine`): `local` for a call over this node's own state, where a refusal is a fault; `isolate` for anything a peer's bytes or order can make refuse, which sets that item aside. A peer's bad message closes its connection alone.
- An engine or store error is never read as an answer (policy `swallowed_failures`; inside an engine transaction: notes/local-store.md, Failed reads).

## Dials
Candidates, reasons and retries: the doc of `driver/dials.rs`.
- A candidate is a transport key. An address says where the key is, whoever gave it, so every name of the key is looked for at each, and a dial that fails holds the address back for all of them. Candidates by name dialed a node that was off once per name, and never looked for a link's name at a configured address.
- A connection is of the one name found on it: from then on the key's other names are dialed for by themselves, whether anybody is shown on that connection or not.
- A name is paced per actor shown there. So one that joined by a link is met as itself at once when the link's actor is done, and a peer that closes each connection is dialed no more often for it.
- Dials are decided last in a step: what a close leaves due has no other wake.
- A dialed connection closes when nothing is shared or under way. A served one is never closed for sharing nothing.
- Hostile address lists: issues/dial-candidates.md.

## Links
`Links { dial, send, close, read, wake }` is all a node needs of the world. Sync never learns how a peer is reached. `TransportLinks` is the product's; tests use an in-memory one.
- A node that closes tells its peers first (`TransportLinks::shutdown`), as quinn sends a close from tasks that end with the runtime. Otherwise a peer counts the node connected until the idle timeout. It waits `TELL_MS` at most, as a peer's acknowledgements decide how long quinn keeps a closed connection.
- Replacing a listener's keys closes sessions made under a key no listener has any more: a revoked contact must not keep a live channel. Sockets stay open, as quinn cannot rebind a port in use.

## Sessions
State per connection, in memory. Requests are answered in order; a reply goes to the module that asked.
- **Stall clock** (spec/sync-streams.md §1): it runs from the last move of the oldest answer the peer owes. A peer trickling bytes can hold its connection at a bounded cost (issues/stall-rule-reads-one-connection.md).
- **Proving again**: as its actor's keys change, a side proves the same actor again (`Opens::show_as`). It never shows a second one.
