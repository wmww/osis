# A secret's status is fixed when it is taken, not derived
> Summary: Whether a box's secret is held for a role or only for opening is fixed when the secret is taken, so a void grant's grantee ends differently by arrival order. The design: record each secret's sources, derive its status from their verdicts and the node's roles now; a judged-void grant keeps nothing (reverses spec/keys.md §15). Not built.
> Priority: normal
> Tags: engine, keys

Spec today: spec/keys.md §9 Reading-only secrets, §15.

## Cause (checked)
`osis_keys::EpochInfo` marks a secret reading-only only by the pending or invalid commits it came from (`reading`); `set_secret` clears them. A secret taken from an applied valid box records nothing of that box, so nothing judges it again once the box's commit stops being applied valid. An action marking it reading-only when a `secrets.0` delta turned invalid was replayed by an open on secrets since taken back from a valid box (`forks::orders_read_alike` and the deleted fork-story and rotation properties failed on the index check): any fix by actions has an order.

## Principle
**A secret is used only while something taken in gives it and the node's roles give its role. It is kept past that only to judge what is still unjudged.** Both are read from what the node holds now, as which parts apply is (spec/commits.md §4 Order independence, Judged again).

This is the integrity rule (notes/forks-principle.md) said of secrets: nothing from a commit not taken in is used. A box is opened by anyone it was sealed to, and its sealer held the secret, so opening protects nothing; using is what the rules limit.

## What each action needs
| Action | Needs | What limits it |
|---|---|---|
| Open entries, boxes, history entries | any kept secret | nothing: the sealer could hand it over anyway |
| Fetch (prove an open) | any kept secret | the source serves by its own head |
| Take further secrets through it | for its role, for them to count; else they are for opening too | nothing from a commit not taken in is used |
| Show a value | for its role, and the content commit applied | a user sees only what its roles give, by its reading |
| Encrypt under, sign (wrap, stamp, Delete, deposit, claim block) | for its role; epoch established, current, not blocked | departures covered; no key crosses sides (an epoch is established on its own side only) |
| Pass on (box, history box, history add, tip add) | for its role; epoch established; the carry, boxing and taken-in-for-keys rules | no key crosses sides; a removed party gains nothing; no history without history |
| Count toward how the thing is held (read, kept in a blind store) | for its role | what a user sees; what is stored |
| Keep the bytes | for its role, or for opening | Lost is dropped |

Only two answers are ever asked: "for its role" and "kept". So two statuses, and no per-action ones.

## The rule
**Recorded**: per held secret, its **sources**: each box or history entry that opened to it, as (the commit that wrote it, the secret that opened it when that is another epoch's). A derived secret's source is its base epoch; a secret the node made, its own rotation or minting commit; a claim's box, the claimed commit. Recording is idempotent and has no order.

**Derived**, each time it is read:
- A source **counts** while the part holding it is applied valid (its box or entry is of the `secrets.0` state, or was until a later write removed it), and what opened it is the node's own key or a secret held for its role. A source whose body dropped under a cover counts as the cover does.
- A source **pends** while its commit is held with a part not yet judged or waiting (pending, unjudgeable, excluded), or what opened it is a secret held only for opening.
- **For its role**: the node's roles give the secret's role (`role_here`; spec/keys.md §15 From a claim as now) and some source counts. Every use above.
- **For opening**: not for its role, and either some source pends, or the roles give its role and some source is held at all. Opens and fetches, nothing else. Capped as now (`MAX_READING`).
- **Otherwise it is lost**: dropped as Lost access says, after the pass that follows the judgement (spec/keys.md §15 When it learns it); held for opening during that pass.

Every route falls out:
- **Applied box, roles give**: for its role. **Roles gone** (removed, lowered, `until`): nothing counts, nothing pends: lost. Whether the removal's rotation removed the box makes no difference, so no tombstone is read.
- **Pending, unjudgeable or excluded commit**: pends: for opening whatever the roles, until it is judged or leaves.
- **Invalid commit, roles give** (another side's rotation at a store whose `role_here` a side raises; a lowered re-sealer's box to a holder): for opening. The holder has no box in the state, so it is re-sealed.
- **Invalid commit, roles do not give** (a lowered admin's void grant): lost, in either arrival order. Grant first: for its role, then lost. Lowering first: for opening while the grant is unjudged, then lost.
- **Valid box in a commit whose grant write is void** (a lowered writer's grant): the box counts for a node whose roles give the role; for the void grantee nothing counts or pends: lost, in either order.
- **History entry**: counts as its part does and as the secret that opened it does. Replaces "held before that entry's ingest" and "the same ingest gave" (spec/keys.md §15 History entries).
- **Through a holder** (G's valid box to M, opened with M's secret held for opening): for opening while M's is, and goes with it.
- **A side switch or a re-judgement** changes verdicts, so statuses follow with no action run.

## A judged-void grant keeps nothing
spec/keys.md §15 says today that a void grant's grantee keeps its boxes' secrets for reading only, for as long as it holds the commit. That rule cannot be kept together with Lost is dropped:
- A removed writer that rotated while offline holds its own rotation, now invalid, boxing itself with every earlier secret in its history box. Kept as a source, it hands the removed node back everything the drop took. The same for any invalid author's box to it.
- Removal and voidness are the same fact at the node: by what it has judged, it holds no role. One of them dropping and the other keeping is a rule per route.
- Watching for a later write that makes the grant stand is not a job for kept secrets. A thing a strong still reaches is followed as a stub, and a box put to the node later is found by its claim (spec/sync-set.md §2 Stubs). Kept secrets stop helping at the next sync rotation anyway.

What it costs: a grant void at its grantee that later stands (a single-use race the sharer's finalization turns) is learned only once a holder boxes the grantee again. A removal that a later write voids already works so.

Tess was told this follows from keeping the strict keys promise and raised no objection; mention it when the build starts.

## Checks
- **Determinism**: status is a function of the sources, their verdicts and the roles. Nodes holding the same commits record the same sources for a secret both hold. The pass before a drop is the one thing timed.
- **Lost is dropped**: a secret outlives its role only by a commit still to be judged, within the caps.
- **Fork properties** (notes/forks-principle.md): 1, 2, 5 read roles alone. 3 and 7: another side's box is in an excluded part, so it pends and its secret is never used or passed on; after a switch the side left stops counting. 4: status converges as verdicts do. 6: a store's `role_here` gives sync where a side does, so every side's boxes open there.
- **Violations of the strict model** (issues/keys-strict-model-leaks.md): unchanged for a hostile grantee, which keeps the bytes. An honest one now drops them in both orders.
- **Against today's rules**: a node uses or passes on a secret only where today's rules allow it, with one widening: a valid box in a commit whose other part is void or pending counts for a node whose roles give the role (today "applied in full" leaves that holder with a box in the state it may not use, and nobody re-seals it). An applied part names nothing the side defeats, so no side's key comes in by it.
- **Models**: none run. `ForkGrant` and `ForkRemoval` model what is sealed to whom and taken in, which this does not change; they hold no status of an honest node's secrets.

## Build
- Keep every source of a held secret (commit, and the opening secret where another epoch's), applied or not; a source dropped under a cover becomes the cover. Own rotations, mintings, derivations and claims record theirs.
- Derive on the view: for its role, for opening, lost (the note's rule). Lost access's trigger becomes "a held secret no rule keeps".
- Ingest records sources without asking the roles.
- spec/keys.md §9 and §15 rewritten to the rule; issues/keys-strict-model-leaks.md's first shape says an honest grantee drops.

## What the build deletes
- Status fixed at take time (`RoleEpochs::set_secret` clearing the sources) and every action that changes it afterwards.
- Local branch `role-inputs-void-wip` (provenance from a tombstone-aware box index; 81 engine lib tests failed): superseded, delete it.
- `may_take_role` as an ingest gate: ingest records sources; the view derives.
- spec/keys.md §15: "a void grant ends nothing ... keeps the secrets"; the two history-entry clauses; "reading-only secrets outliving their source commit" as its own trigger (the one trigger is a secret no rule keeps); and, to confirm in the build, the two sub-clauses of When it learns it about pending commits, which the pends rule should give.
- spec/keys.md §9 "applied in full and valid" for what a box gives: counting is by part, pending by commit.

## Tests disabled on this issue
osis-engine; `--lib` unless marked. Re-enable each with its intent corrected:
- `rotation::tests_property::a_void_grantee_reads_nothing_of_the_thing_in_either_order`: A lowered to reader. Today X reached by the grant first reads `[Some(1), Some(1)]` and holds M's read epoch for its role; reached by the lowering first it reads `[None, None]` and holds it for opening. To expect: `[None, None]` and no secret, both orders.
- `rotation::tests_property::a_lowered_writers_void_grantee_reads_nothing_in_either_order`: A lowered to writer; the box part stays valid, the grant write is void. Same expectation.
- `rotation::tests_property::a_void_grants_secrets_are_opening_only_once_the_lowering_arrives`: to expect no role and no encrypting, then nothing held of M or G once the pass ends.
- `flows::single_use_loser_reads_again_once_finalized` (`--test it`): to expect the loser dropping K's and the target's secrets, and reading again once the finalization makes its redemption stand.

Then delete this issue.

What each of those tests gets right and wrong today:
- `a_void_grantee_reads_nothing_of_the_thing_in_either_order`, `a_lowered_writers_void_grantee_reads_nothing_in_either_order`: right that X reads nothing and ends alike in both orders. Wrong that it ends holding the epoch: it holds none.
- `a_void_grants_secrets_are_opening_only_once_the_lowering_arrives`: right that X holds neither M nor G for a role and encrypts under nothing. Wrong that it still opens them once the pass ends.
- `single_use_loser_reads_again_once_finalized`: right that the loser reads again once its redemption stands, and that the audited redeemer drops. Wrong that the loser drops nothing meanwhile; it reads again by its redemption's boxes counting once more and the finalization's box.
- `a_grant_by_a_lowered_admin_leaves_its_grantee_opening_only` (enabled): its "X opens by M's read epoch" holds only until the pass ends.

## Open
- Whether §15 From a claim folds into opening (the claimant's box pends) was not studied; it stays as a way the roles give.
- Narrowing "through a holder": judging a grant on M needs nothing of G. Kept uniform with history entries for one rule; costs an unjudged grantee G's bytes while the grant is unjudged.
