# Admin rank (not built)
> Summary: A design modelled and not built: every admin grant carries a rank and an admin touches only grants of holders it outranks, so admins of different rank never fight. Kept because rank alone does not solve double-spend (a key can equivocate about its own past), so it is not the answer to admin disputes; forks are (notes/forks-principle.md). The rules and what the model (roles-model `paths::rank`) checks.

## Why not
Rank makes conflicts between different admins deterministic, but one key can equivocate about its own past: two backdated handovers, each omitting the other, and without a witness nothing tells the genuine one from a fabricated one. For a key's self-equivocation rank picks "the timestamp decides", so any key once senior can backdate a takeover, forever. The choices are: changing admin made permanently impossible (rank alone); old admins keeping the power to lock or destroy; forks; an external trust provider (ruled out). Forks are the design (notes/forks-principle.md). Rank, or recovery built on it (a senior recovery holder), may come back on their own merits, not as the answer to disputes.

What the model found holds otherwise: roles-model `paths::rank` (300,000 worlds with backdating, lists, holders and recovery commits) finds no failure: every node reads one roster from the commits alone (no trust set), no lowering's fate is a choice, a junior's backdated acts never survive a senior's lowering that did not list them, and honest histories read as without rank wherever rank did not act. Each of eight weakened rules fails a property.

## Rules
- An admin grant carries a **rank**: an unsigned integer (u32), **0 the most senior**. A mint admin's record grant and a record's key are rank 0. Say **outranks**, **senior**, **junior**; never above/higher/lower for rank.
- A write may touch a grant (lower, remove, re-rank, set `until`) only if its author outranks that grant's holder, or is that holder (a holder may lower or remove its own grant, its rank included: only to a junior rank). A holder below admin has no rank: any admin touches it.
- A grant of admin gives any rank up to the granter's own. Default for a plain admin grant: the granter's rank + 10 (an admin you add, you can remove).
- A commit's grant writes are judged against the state before it, so one commit may grant or re-rank another at its author's rank and lower its author: the way to put someone senior to yourself (a recovery key senior to the mint admin).
- Acting through a holder H, a party's rank on T is H's grant's rank on T (the path's last hop); a write is judged by its stated path's. A party's rank on T (what an app shows) is the most senior over its paths.

**Rank and the walk** (what the model needed; each fails a property without it, controls in its module doc):
1. **A re-rank junior is a lowering**: a write takes its hop down in rank as in role, and is judged with its list. Without it a junior re-ranked junior keeps its backdated acts at its old rank (`-rerank-free`).
2. **Reach**: an author reaches the values one rank junior to its own and below. A lowering puts in question only what the hop as restored gave within its author's reach: no list voids what its author could not have touched (`-no-reach`: a junior, by having a holder it administers leave, then lowering that holder, voids a senior's act through it).
3. **Restoring within reach**: an explicit write resets the hop as restored only where the restored value is within its author's reach; what it could not judge stays for a senior's lowering to judge (`-full-restore`: a junior's lowering, kept by reach from voiding the grant it holds by, then shields that grant from the senior's later removal).
4. **An applied verdict never lands on a holder that outranks its author** there (a later pass can raise the holder back, its self-removal dropped) (`-verdict-any`).
5. **An unapplied part needs the hop as restored**, not the least it could apply by (today's "least need" is admin, which a junior rank still meets) (`-least-need`). A self-removal needs the value it lowered.

Today's judged-once verdicts, drops, `keeps` and passes stay as they are (a void verdict standing for the walk or for its pass alone changes no property).

## What follows
- Removal power is a strict order at each point of the timeline, so no fight: a counter-removal by a junior is invalid whatever its timestamp. Every node computes one result; no sides.
- Backdating is handled by the lowering's list, as for writers today: a lowering names the commits resting on its hop that its author had received, and the lowered party's unlisted acts ordered before it within its author's reach are dropped. With rank only the senior's lowering is valid, so the list voids the junior's backdated acts and nothing voids the senior's.
- A holder that moved itself junior still acted as the senior it was at an earlier `ts`: a backdated act from then stands against those it then outranked (the model's properties exclude it; it is the holder's own choice to move junior while keeping its key).
- Equal ranks with nothing senior are permanent peers: an account either sets up a senior recovery holder or cannot remove its devices remotely.
- Keys are unaffected: every admin holds admin secrets; every rotation boxes every current holder. A key's admin grant carries a rank like any grant.
- Taking the most senior rank's key takes the thing: keep it offline (recovery key). A thief holding a junior admin can make nothing senior to its own rank, which answers most of issues/recovery-design.md.

## The model
roles-model `paths::rank` (core/test/roles-model/src/paths/rank.rs): self-contained, grant writes only (no `until`, may-grant, keys or content). Properties: `order` (any arrival order reads alike; the reading has no other input), `dispute` (trusting a lowering as today's trust set does, its seeds limited to authors it outranked, never changes whether it applies), `undone`, `survived`, `kept` (a lowering's lowered party's later acts never undo it, never apply with a need it took, never undo what it listed), `honest` (honest histories read as today's where rank did not act). Hand worlds: one per ability and per rule above.

The abilities (hand worlds): 1. a senior lowers or removes a junior, and the junior's counter-removal is void at any `ts`; 2. a holder moves itself junior (never senior) and is then touchable by those now senior; 3. a grant gives a rank up to the granter's own, default + 10, and the granter removes the default-ranked admin but not an equal one; 4. one commit grants a recovery holder at the author's rank and moves the author junior, after which the holder removes the author and not the reverse; 5. rank through a holder is the last hop's, a party's rank the most senior over its paths.
