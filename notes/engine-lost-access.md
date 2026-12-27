# Engine: lost access and forgetting
> Summary: How a node drops what it lost read on: one verdict per thing, why it waits for a pass, losses by time, what forgetting erases, kept copies, self-revokes.

Rules: spec/keys.md §12, §13. Code: `keys/lost.rs`, `retention/forget.rs`; when to act is osis-sync's `leave` (notes/sync-leave.md).

**Principle: a thing is lost while the node holds keys or content of it and its role there is below read.** Both sides of that are read from what is held now, so nothing is a loss because of how or when a write came. Own writes go with the rest.

## Why it waits
- `Engine::lost` says whether and how a thing is lost; the drop comes once the passes under way have ended and it is still lost. A revoke may arrive before the grant that came after it. A role that returns by then ends the wait and drops nothing.
- The wait is for forgetting alone. The node reads and writes on what it holds.
- An app driving the engine without sync has no passes, and drops at once.
- Rejected: a list of losses fed by arriving role commits. Every cause needed its own feeding, and the wait a second list.

## By time alone
Where only an `until` took the role, the thing gets a record of when that was found, and drops once this node's own writes are held elsewhere, or after `LOST_HEARD_WAIT_MS`. Rejected: a peer's refusal as the sign, since any reader could then make it drop.

## The drop
- `Engine::lose` takes the thing's keys and content in one transaction. Left with sync, it keeps what a blind store holds. Role commits stay while something held needs them (`retention::needed`).
- **What is shredded**: aspect states and tables, the parts in stored commits (a commit left with none is deleted, so a later grant fetches it), pending parts, per-aspect rows, timers, and ciphertext nothing else names.
- It costs nothing for what was not lost, and reads afterwards as a fresh open of the store would. A party granted again gets content only by sync: its writes that reached nobody are gone.
- No sealed key is opened of a thing on which the node's role gives no read (`keys/open.rs`), or what was dropped would be taken again, without end.

## Kept copies
- Which ways keep a copy is the least set over ended grants that say retain, so copies cannot keep each other alive. Things lost together are judged together.
- A copy keeps its content and loses its keys: no sync, no write, no later part. Who reads it through the API: notes/client-port.md §3.

## Self-revokes
`Engine::removal_done` says one is out (notes/sync-status.md), and the thing drops if nothing else keeps it. A wrong one ends a wait and drops nothing still read. There is no time limit: a peer that never takes the revoke keeps it waiting. Rejected: a refusal, or a new key without the leaver, as the sign (a hostile peer gives either for free); dropping in the revoke's own transaction (it still has to be given to somebody).
