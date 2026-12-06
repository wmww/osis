# Admin rank
> Summary: Design direction (Tess, not built): every admin grant carries a rank; an admin may touch only grants of holders it outranks, so no two admins can remove each other and admin disputes (forks) disappear. The rules, the words, what it deletes, accounts and recovery, open points. Replaces the forks proposal (issues/forks.md).

## Rules
- An admin grant carries a **rank**: a non-negative integer, **0 the most senior**. A mint admin's record grant is rank 0. Say **outranks**, **senior**, **junior**; never above/higher/lower for rank.
- A write may touch a grant (lower, remove, re-rank, set `until`) only if its author outranks that grant's holder, or is that holder (a holder may lower or remove its own grant, its rank included).
- A grant of admin gives any rank up to the granter's own. Default for a plain admin grant: the granter's rank + 1 (an admin you add, you can remove).
- A commit's grant writes are judged against the state before it, so one commit may grant or re-rank another at its author's rank and lower its author: the way to put someone senior to yourself (a recovery key senior to the mint admin).
- Acting through a holder H, a party's rank on T is H's grant's rank on T (the path's last hop); with several paths, the most senior.

## What follows
- Removal power is a strict order, so no cycle and no fight: a counter-removal by a junior is invalid whatever its timestamp. Every node computes one result; no sides.
- A removed admin's backdated acts within its old reach (on its juniors) stand; the senior that removed it outranks them all and redoes them. An unlisted destruction request is cancelled by the lowering as today.
- Equal ranks with nothing senior are permanent peers: an account either sets up a senior recovery holder or cannot revoke its devices remotely (Tess: either may be right by context).
- Keys are unaffected: every admin holds admin secrets; every rotation boxes every current holder.
- Taking the most senior rank's key takes the thing: keep it offline (recovery key).

## What it deletes
The dispute layer: trust sets, dispute detection and sides (engine `sides.rs`, `osis::{disputes, on_dispute, choose_side}`), seeds and the walk's trust strata, contested lowerings, foreign keysets by fight, storage under a fork, the forks proposal and its open question. Concurrent rotations by honest rotators still fork key epochs (ordinary concurrency, kept).

## Open
- A model (roles-model `paths`) of rank with backdating and holders, failing under weakened rules.
- Account shapes (devices at one rank with or without a senior recovery holder) in osis-account and the app.
- The API: rank on `grant`, re-rank, the default.
