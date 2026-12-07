# Forks: the principle
> Summary: Proposal (not built): what a fork is (two lowerings that each cut the other off, neither author having seen the other), what a side is (which lowering's frontier a node believes over the stamps: main's trust set), and what a side excludes (the defeated lowerings of disputed hops, and by the ordinary "held only with what it names" rule everything whose keys depend on them). Answers the filter audit's two findings, weighs exact causal frontiers and the other candidates by fork-aware rules outside the subsystem, lists what stays open, drafts the spec section; model `ForkSeed.tla`.

## The philosophy
A lowering spends its holder's authority: its list (frontier) is its author's cut of what that holder did on the hop. Stamps are the signer's to choose, so where two lowerings each cut the other off and neither author saw the other, the signed data admits two role timelines and nothing signed orders them (notes/disputes.md, What no conflict rule escapes). Each node orders them by what it alone knows (its own acts, what it held first, its user's choice): that is its side. A side changes nothing but what depends on the fork, and only key references make a commit depend on it: who a commit gives keys or authority to is decided by the keysets it names, and those keysets carry the lowerings they were made knowing. A commit that names no defeated lowering, directly or through what it names, means the same on both sides and has no side.

## Definitions
- **Lowering, list, hop**: spec/permissions.md §5.1. Only explicit lowerings carrying a frontier take part.
- **Fight**: a held lowering R whose trust would change the node's reading (main's dispute, §5.1 Trust set). Its **disputed hop** is the hop R lowers. Fights are found by main's probes (trust switched on per candidate).
- **Side**: the trust set: lowerings whose frontier the node believes over the stamps (own, held first, chosen; §5.1 Sides). With no recorded side the walk's order (earliest stamp) is the side, as main already says for a new node. There is always a side; no "against" input.
- **Fork lowerings** F: the held lowerings of disputed hops whose application differs between the node's reading and some probe. **Defeated**: those of F the node's reading does not apply.
- **Held only with what it names** (general, not fork-aware; most of it is main's): a keyset is held only with every lowering it carries (spec/crypto.md §4 Held keyset); an epoch is established only with its own keyset held and the keysets its boxes name; a grant or re-seal applies only with the holder keysets its boxes name. A defeated lowering counts, for everything that names it, as not held.
- **Excluded**: whatever is not held, applied or established because of that. Excluded and pending read alike.

## Properties
1. **No take-over at honest-first nodes**: a node that made, held first or chose a lowering reads it applied, whatever the stamps (main's rule, unchanged).
2. **No irrevocable control**: every side is a local answer; switching re-reads (main's T, T', T reads as T).
3. **No cross-side key leak**: a write whose epoch depends on a fork (its keys reach a party through a disputed hop) is read by no party its writer's side removed; a grant made on a side gives nothing on the other. A write whose keys do not depend on the fork has the same readers on both sides, and what they do with it is theirs (Tess: a write under a shared pre-fork epoch counts on both sides).
4. **Convergence**: same held commits and same trust set read alike. Letting go any excluded commit changes no reading (excluded reads as pending).
5. **Locality**: a side changes nothing outside what the disputed thing reaches through keys.

## The mechanism
1. Walk with the trust set (main: seeds into D, void redone), over the held set less what is excluded.
2. Probes as main's detection gives F; defeated = F less what the reading applies.
3. Defeated lowerings count as not held to what names them; the rest follows from the general rule above. The walk of step 1 is then read once more without the excluded grant writes; F is not recomputed (stratified: step 2 reads the walk over the held set before exclusion).
4. **Stale reads excluded boxes**: a box the node holds whose keyset is excluded makes its epoch stale (exclusion decides history, never who can open a key). This is the one fork-aware rule in keys.
5. **Keep**: the defeated lowering of each told fight (main's "contested write alone"); bodies with an excluded box into an epoch current at the node, until it is superseded. Everything else excluded gives nothing and goes.

Why it holds: an honest node that has a side and knows a departure through a disputed hop must rotate before encrypting under the thing (the old epoch does not cover it), so its epochs carry its side's lowering (carried lowerings, main) and are not established on the other side; grants it makes box the holder at its side's keyset. Every keyset of a side carries that side's fight lowering for as long as the removed party is not re-granted there.

## Answers to the audit (notes/forks-audit.md)
- **"A commit's side is its writer's local view, unsigned."** True, and nothing here reads it. The property is restated (3) so that only commits whose meaning depends on the fork have a side, and for exactly those the dependency is signed: the keysets they name and the lowerings those carry. There are no proxy naming rules: the closure is the dependency relation judging already needs ("held only with what it names"), which must be complete anyway, or an honest node judges a commit without its keys. Snapshot copies: the seeds are grant writes, which are never compacted; a keyset in a `keys.0` snapshot is held only with its carried lowerings, so the snapshot path is covered by the same clause. What the filter listed as leaks (shared-epoch writes, the race, a re-written keyset) are inside property 3, not breaches of it.
- **"You cannot drop the other side's commits and stay a function of what is held."** Here the only seeds are fight lowerings, which the node keeps while it tells their fight (main already keeps them); everything else is excluded only through them, and excluded reads as pending, so dropping it, or later the seed itself, leaves every reading unchanged. No gone marks, no records at release. Determinism is main's: held commits and trust set.
- **Fixpoint**: none beyond main's walk and void. F comes from the probes over the held set; exclusion is a forward closure over a DAG (names are hashes of earlier commits).
- Of the audit's 16 outside rules, this keeps: 2 (carried lowerings below M: already on main), 4 generalized (Stale reads excluded boxes), and the keep rule's clause (main has it). It drops 1 (write epoch header: a write under an epoch the node never establishes is never opened, so it applies nowhere there by the ordinary stuck-part rule; cost below), 3, 5, 6, 7, 8 (main's list rule already leaves out what would void the lowering), 9, 10, 11, 12, 13 (sync deletes only by verdict), 15 is main's; 14 (switch pulls anew) stays as main has it.

## Candidates
Outside rules = fork-aware rules outside the walk wrapper and the sides store.

| Candidate | Outside rules | Costs and verdict |
|---|---|---|
| Main today (trust set, Foreign by box records, storage under a fork designed) | 5: walk, Foreign + box records, keep, storage delete check, re-pull | leaks: Foreign carries the other side's epochs in history boxes |
| Filter (Binnacle) | 16 by the audit's count | not a function of held data; non-monotone fixpoint; blockers |
| **Exact causal frontier**: each commit carries its author's causal heads; a side excludes the loser and its causal future | wire, commits (pending on predecessors), sync (causal delivery), forgetting and compaction (dangling heads), ephemeral commits, privacy of other things' commit IDs: about 6 | Wrong as well as costly: Bob's write on an unrelated thing after hearing of the fight is in its causal future, so it would vanish on the other side (breaks locality, 5). Scoped to the thing's reach it becomes "the lowerings below this thing that its author applied", which is carried lowerings at commit instead of rotation granularity. Size: one head set per thing written, unbounded under concurrency, or a vector per node. Rejected. |
| Per-thing or per-hop exclusion (coarser units) | as below | per hop is the trust set itself (validity only); per thing loses every honest third party's writes on the forked thing. Neither reaches keys. |
| **This proposal** | 1 (Stale reads excluded boxes) plus one general clause (held only with what it names) | probes as main; one more walk per update while a fight is held |
| Two things per fork, freeze, rank | as in the filter's table | rejected there |

## Model
`core/test/tla/rotation/ForkSeed.tla` (README there): an indirect fight (Z, made admin by Q's backdated grant, removes P; no seed of P's removal of Q), and a race lowering on a hop no fight lowers (Q removes O after its own removal, with its rotation). It decides the seed: lowerings of disputed hops (the rule: no violation in 7.5M distinct states, unfinished; with no fight, the race alone, it passes at 1.2M) against three weaker or broader seeds that each fail: only the trust set's seeds (`NoLeak`: the other side re-seals its holder into this side's epoch), side-dependent lowerings on any hop (`Shared`: a pre-side epoch made knowing the race lowering vanishes on the honest side), every unapplied lowering (`Shared`, from the plain race with no fight). Table: core/test/tla/rotation/README.md. ForkFilter's world (a direct fight) reads the same under this rule as under the filter, so its results carry over (FF_pre, FF_grant, the controls).
- The filter's fixpoint reaches the rule's set in this world (with "plus that commit", Q's race lowering is not contested); the rule gets it in one pass. No general equivalence is shown.
- Not modelled: the stratification (a check for roles-model: the reading after exclusion applies exactly the fork lowerings the reading before it applied), Stale reading excluded boxes (needs both sides boxing into one shared epoch), roles-model worlds 340, 375, 8641, 12353 (to run under this rule before building).

## What leaks or stays open
- **Shared epochs**: a write under an epoch made before the fight counts on both sides, read by that epoch's holders on both. Two sides re-sealing the forked holder into one shared epoch at once: a write made there before the other side's box arrives reaches its party (the race class); after it arrives, item 4 rotates.
- **A backdated lowering reaches back to its stamp on its own side**: there, the other party's lowerings after that stamp are defeated, and epochs made knowing them (honest, pre-fight in real time) are excluded. Only the side believing the backdate loses that history.
- **No-order nodes take the walk's side** (earliest stamp: the backdater's), as main.
- **Other-side ciphertext**: without a write-epoch field a write under the other side's epoch stays a valid, stuck body where it is received. Most never arrive (each side's head differs), but a store syncing both heads keeps them. Trade-off for Tess below.
- The stratified step 3 is argued, not checked.

## For Tess
- **Write epoch in the header** (about 40 bytes per thing per commit): with it, a write under the other side's epoch is excluded and let go; without it, it stays as stuck ciphertext at nodes that receive it. Proposal: without.
- **Seed scope**: excluding by disputed hops loses, on the backdater's side only, pre-fight history made knowing the other party's later lowerings; excluding more loses honest race history on the honest side (`ForkSeed`). Proposal: disputed hops.

## Spec draft (replaces spec/permissions.md §5.1 Sides' keep clause and spec/crypto.md §4 Foreign, Box records)
**Fork lowerings**: a lowering of a hop some dispute lowers whose application differs between the node's reading and the reading with one dispute's trust switched. **Defeated**: a fork lowering the reading does not apply. A defeated lowering counts as not held to every rule that reads what holds it (Held keyset, Established, a grant's or re-seal's boxed keysets). The reading is the walk over what is held less what so counts. Stale reads every held box, its keyset counting as invalid where so excluded. A node keeps a defeated lowering while it tells its dispute, and a body with such a box while that epoch is current; nothing else.
