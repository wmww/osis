# Engine: lost access and forgetting
> Summary: How a node drops what it lost read on: one verdict per thing, why it waits for a pass, what forgetting erases, kept copies, self-revokes.

Rules: spec/keys.md §12, §13. Code: `keys/lost.rs`, `retention/forget.rs`; when to act is osis-sync's `leave` (notes/sync-leave.md).

**Principle: a thing is lost while the node holds keys or content of it and its role there is below read.** Both sides of that are read from what is held now, so nothing is a loss because of how or when a write came. Rejected: a list of losses fed by arriving role commits, as every cause needed its own feeding. Own writes go with the rest.

- **Why it waits**: `Engine::lost` says whether a thing is lost; the drop comes once the passes under way have ended and it is still lost. A revoke may arrive before the grant that came after it. The wait is for forgetting alone: the node reads and writes on what it holds. An app driving the engine without sync has no passes, and drops at once.
- **What is shredded** (`Engine::lose`, one transaction): the thing's keys, aspect states and tables, its parts in stored commits (a commit left with none is deleted, so a later grant fetches it), pending parts, timers, and ciphertext nothing else names. Left with sync, a node keeps what a blind store holds. Role commits stay while something held needs them (`retention::needed`).
- **The seeds** of a lost thing's actors go too, unless the node acts as them by another thing.
- It reads afterwards as a fresh open of the store would. A party granted again gets content only by sync: its writes that reached nobody are gone.
- No seal is opened of a thing on which the node's role gives no read, or what was dropped would be taken again, without end.

## Kept copies
A way to a thing is an actor on it. Which ways keep a copy is the least set over ended grants that say retain, so copies cannot keep each other alive; the lost things behind an actor are judged with it, so the order in which they are acted on changes nothing. A copy keeps its content and loses its keys: no sync, no write, no later part. Who reads it through the API: notes/client-port.md §3.

## Self-revokes
`Engine::revoke_done` says one is out (notes/sync-status.md), and the thing drops if nothing else keeps it. There is no time limit: a peer that never takes the revoke keeps it waiting. Several nodes may be behind the actor that leaves (spec/keys.md §12; the model: `git show db9ebab027:core/test/roles-model/src/leave.rs`). One of them that may not rotate the thing judges its keys as if the leave were not applied, until the leave is out. Each weaker rule fails: not rotating first where it may (it would go on under a key the others open); counting the leaver's own nodes as holding the leave, or not waiting for them (two of them drop the thing, and no node that stays ever hears); applying the leave at once. Rejected: a refusal, or a new key without the leaver, as the sign (a hostile peer gives either for free); dropping in the revoke's own transaction (it still has to be given to somebody).
