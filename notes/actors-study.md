# Explicit actors: a study
> Summary: Design study (not built): should a thing have to be made an actor, by someone with roles on it, before it can be granted roles? Verdict: not as "actor = independent" (the lines differ); as a gate where making an actor is the holder's promotion, it fixes the dependent-holder face and nothing else, so alone it is not worth it. Worth adopting only with a fix for the second line (things granted roles on them); one candidate, targets that stay dependent, needs actors and is open at opens, steps and departures.

Inputs: issues/dependent-things.md (and its section on branch `cleat-addresses`), the address design (`notes/thing-addresses` on that branch), issues/dependent-carriage.md case 5, issues/behaviour-depends-on-own-keys.md, issues/own-secrets-waits.md. D a dependent thing, D' the same thing independent, I D's independent.

## Verdict
- **Actor = independent: reject.** The lines differ. Independent things are actors plus things granted roles on them (targets), things minted with a key, and the mint admins up the record chain of an independent thing (spec/permissions.md §3). Showing the split shows all of those, so it is not the same idea made friendlier.
- **Actor as a gate whose making promotes (Tess's variant): sound, narrow.** Only actors can be granted roles; making a thing an actor gives it keys, by someone who may. It fixes the dependent holder completely and `Osis::keys`. It leaves every other face, the serious "promotion needs an admin" on targets among them. By the rule that actors are worth it only as part of a whole fix: **do not build it alone.**
- **Actors plus targets that stay dependent (half-baked):** the only route found where actors are part of a fix for both serious faces. Open points below; model before trusting.

## Two lines
1. **Holder line**: a thing is granted a role on something. Sealing to it needs a published keyset of its own, written by a node that may rotate its roles. A granter with no role on the holder cannot write one, and sealing through the holder's independent fails at the holder's later promotion (issues/dependent-things.md on the branch, Sealing through the independent). So **any** fix needs someone with roles on the holder to act before the grant. Actors make that act explicit: this is the strongest argument for the idea.
2. **Target line**: a thing gets a grant on it. Today it promotes first: a rotation of all four roles, which only an admin may make. So a may-grant writer is refused (`needs: Admin`), and a due promotion waits on an admin's pass. Actors do not touch this line.

A non-actor still holds roles by minting: a mint admin holds admin on what is minted with it, actor or not. Requiring mint admins to be actors would end near-free dependents (a doc's parts minted with the doc), so the gate is on grant writes only.

## Variant: actor as a gate (making an actor is the holder's promotion)
- **Rule**: a grant names a thing as holder only if it is an actor. Making a thing an actor is a rotation of its four roles writing published KEM keys (spec/crypto.md §3, Published KEM keys; today's `create_with_keys` and first-grant promotion of a holder, moved earlier). In core it need not be a new flag: an actor is a thing whose current keysets publish KEM keys, and a grant to anything else has nothing to seal to. The API refuses it (a "not an actor" error).
- **Who**: an admin of the thing (all four keysets: a holder granted admin is boxed at its admin keyset). A writer may rotate only sync, read and write, so a writer-made actor could be granted up to write only: a second visible difference, so not offered unless Tess wants it.
- **Cases**:
  - A may-grant writer granting to an actor it does not admin: works, unilateral, no promotion.
  - Granting to a non-actor: refused, plainly, at once (today: refused or left out until an admin node's pass, unseen).
  - A thing that should hold a role, nobody with roles on it present: refused until its admin makes it an actor. An adminless non-actor can never become one. Visible and explainable, but still a wait on someone (issues/waits-on-a-designated-node.md shape, turned from a silent stall into a refusal).
- **Undoing**: "no kind of thing is permanently distinct" (notes/principles.md) wants a way back. Un-making an actor must end the roles it holds (self-removals, each with its rotations, O(roles held)); a grant concurrent with it leaves a non-actor holding a role until one of its admin nodes removes it again: a new duty. Or the step is one-way, a second fixed fact beside the mint admin. Question for Tess.

| face (issues/dependent-things.md, branch) | gate alone |
|---|---|
| grant to a dependent holder | fixed: never needed |
| promotion needs an admin: may-grant writer granting on D | not touched |
| due promotion waits on an admin pass | holder side gone; target side not touched |
| a mint admin up the chain promoted with a target | not touched (target line) |
| `Osis::keys` | fixed: keys are an actor's; `keys(non-actor)` is a "not an actor" error |
| delete keys up the record chain, depth, record naming the mint admin | not touched |
| grants without history through the mint admin | not touched |
| carriage, public read, bridges, sync-only referrer | not touched (the address design fixes them) |

## Half-baked: targets stay dependent (needs actors)
A grant on D, holder H an actor, boxes D's **derived** secrets to H's keyset; D gets no secrets of its own. D promotes only when a rotation of D itself is due (a departure from D, a cut), made by whoever makes that rotation.
- **Why it needs actors**: boxing a derived epoch needs the holder's keys; with every holder an actor that is always there. Without actors this is the dropped sealing-through-the-independent design.
- **Solves**: the may-grant writer refused a grant on D (a grant boxes; any granter holding the role holds the derived secret). The due promotion at first grant (none; promotion becomes a required rotation, judged by the same rules as for D'). The chain of mint admins promoted with a target (D's mint admin derives; no box to it until D promotes).
- **Cost**: on each rotation of I, D's derived epoch changes and H must be re-boxed (existing re-seal duty, made required before encrypting under D). Per I rotation one box per extra holder of each such D; today each promoted D rotates there anyway, so no worse. Nothing per non-shared dependent.
- **Does not solve, or open**:
  - A departure from D by a writer (may-grant writer removing its grantee; a self-removal): promotion rotates all four roles, so it needs an admin; for D' a writer covers it. Fixed only if a writer may promote the roles it rotates (per-role dependence). Unchecked: steps and step keys are an admin's (spec/crypto.md §3).
  - **Opens** (address design): an open covers X only from X or its record chain. H's node holds no role on I, so it opens nothing covering D. Needs a derived sync and read proof for D (derived step secret), i.e. derived steps. Not designed.
  - History: a grant with history boxes D's earlier derived epochs one by one, or writes a history box at the current derived epoch (grants may). Floors: a cut is a rotation, so promotion.
  - Delete keys, depth, record naming the mint admin: not touched.
  - Redefines dependent as "derived secrets", grant writes allowed (spec/permissions.md §3).

## What an actor and a non-actor see differently (gate variant)
- Can be granted roles; can redeem a link as joiner (joining is a grant); shows keys (`keys`, `grant_keys`). All follow from "can be granted roles".
- Cost: an actor pays independent cost from the start (~10-18 KB at rest; a rotation when a holder is removed upstream of it). Cost, stated as such.
- Holding admin by minting: a non-actor does (above). The one difference that is not "can be granted": counts against.
- Un-making: ends the roles held, or impossible (above). Counts against either way.
- Same as before for both: sync, addresses, privacy toward keepers (keys only change).

## How it meshes
- **Address design**: orthogonal; actors change keys only. Opens per independent: actors are independent. The half-baked variant is not orthogonal (opens, above).
- **Forks** (issues/forks.md): making an actor is a rotation; under a fight each side's keysets are its own, and a grant names the holder keyset it seals to, so a grant to an actor on one side applies nowhere on the other. Nothing new, as long as the gate is "has keys", never a validity rule reading a flag on another thing.
- **Umbrellas**: issues/waits-on-a-designated-node.md loses the holder half of "a dependent's promotion"; the target half stays (the half-baked variant would remove it except for a writer's departure). issues/diverged-while-held.md, issues/work-grows-past-change.md: nothing changes; making an actor costs a promotion (O(depth)), un-making O(roles held).
- **API** (notes/api-design.md): one way to make a holder: `create_with_keys` becomes creating an actor, plus a way to make an existing thing one; `grant`, `redeem`'s joiner and `keys` read "actor". `create`'s doc on lighter things stays (cost). Apps already make holders explicitly: realms, accounts, nodes, link keys are minted with keys (notes/realms.md); a chat or shared tag that holds roles would be made an actor.

## Deletes and adds (gate variant)
- Deletes: promotion of a holder at its first grant (spec/permissions.md §3, "a thing that is to be granted a role ... becomes independent first"); the holder side of the admin-pass promotion (issues/own-secrets-waits.md); "keys shown by hand" special cases for keyless holders; `UnknownKeys` for a thing that is no actor (becomes a "not an actor" error); issues/dependent-carriage.md case 5.
- Adds: a model rule (only actors are granted roles), removing what a user can do today (grant to any thing), so a vision change; an API call to make an actor; an error; the undo question.

## Questions for Tess
1. Is the gate worth it for the holder face alone, given it fixes nothing on the target line? This study says no, unless the target line gets a fix (the half-baked variant, or per-role promotion) at the same time.
2. One-way, or un-making that ends the roles held?
3. Admins only, or writers too (an actor granted up to write only)?
