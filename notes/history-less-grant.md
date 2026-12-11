# Grants without history (from now)
> Summary: A grant that hands no earlier history (`GrantOpts::reads`, `grant --reads`): what a newcomer gets, why each rule, how the engine builds it, the retired NoHistory.tla model's findings.

## What a newcomer gets
- **The current state, never a commit from before**: no earlier version and no past signal fire. A document shows its finished text; a chat no past message but its settings and name. Hiding existing content while showing new additions is not a mode.
- Two choices per grant: from its grant, or all history; a per-thing default is an aspect, set like the history retention setting. Showing history later is a later grant with history.
- **Removed and re-added without history**: keeps what it read before its removal, never what was written between removal and re-add. A member's new node may sync anything its account's existing nodes display.
- Every epoch that follows its grant and every role commit on the thing, wherever made. Content written beside the grant under a concurrent epoch whose rotator did not know it never reaches it; two history-less adds at once each read what was written around the other's add.
- A hostile member granted without history gets nothing from before its grant, by its own rotations with any floor or listing, or through anyone it grants with history.
- No API surfaces entries the holder cannot open, nor counts of them. A snapshot does carry CRDT metadata no read shows (authors and stamps of live writes, sequence anchors, max/min and counter contributions, hidden concurrent writes, where and when text was deleted). Rejected: a snapshot form for these grants dropping them (CRDT rule changes for metadata only, and the position writes and stamps cannot go anyway).

## Why each rule
Principle: a box or history entry hands a secret only to a party entitled to it; a holder granted without history is entitled to what follows its grant and to what its account's nodes could already read. Every rule is that principle at one writer of boxes or entries, or at one holder of an epoch.
- **The grant's rotation removes no box**: prior holders keep their boxes at the epochs it lists, which open everything before.
- **Floors live in history entries, never keysets**: only a holder of the epoch's secret writes an entry, and could hand all it opens anyway, while any writer may write a `keys.0` body of an epoch it does not hold (X_floor_any). Floors read as at most n, else a high floor on an own epoch is carried past a later grant without history (X_cap_nocap).
- **A rotation's floor** is the greatest of its rotator's and the holders it boxes, not of what it lists: a lister may hold no listed secret.
- **A party's floor** is its newest grant's (a party hands no history it was not given), the least over its paths, read by the newest grant, never at a rotation's point (a re-added member may stamp a rotation before its removal). A self-rewrite lowering a floor is no lowering, else a history-less admin of a holder hands it history by self-removal.
- **The carry rule judges the rotator too**: the rotator holds e by writing its rotation, which no box rule screens (X_hostile_norotator).
- **The boxing rule** is needed beside it: a concurrent epoch made beside the grant by a rotator not knowing the grant carries the past, and re-sealing the newcomer there hands it over (X_nohist_nofloor). A holder's own nodes count no epoch below their floor as current (X_readd).
- **Only read has floors**: write, admin and sync history hands no content.
- **Roles secrets**: a history-less holder must hold the role commits holders keep, to judge as they do (the roster, named commits, the forks; no projection of the role history is enough). So role parts go under a sync epoch's roles secret (spec/keys.md §7 Roles secrets): sync has no floors. Without it n never meets the names of its grant's rotation (X_names_noroles).
- **Low floor**: a current epoch whose floor is below a holder's bars its re-seal there, so read is rotated; not while the node holds an unsuperseded epoch whose names it does not meet, since it may lack a removal (X_rmrace).
- **Re-add without history** is a grant without history that also boxes the member at each epoch its removal's rotation listed (ReaddFresh).
- **Grant changes** keep the history choice unless their writer shows history: else promoting or renewing a history-less holder would hand it history.

## How it is built
- **Floors** on the read role of the established view (`rotation::floors`, `RoleEpochs::set_floors`, `carries`, `allows`); `party_floor` is 0 at once while no grant on the thing carries a floor, so things never granted without history pay nothing.
- **Granted without history**: commits stay out by the floor clause of Passing on; state goes in compaction snapshots. A writer holding a body below its seal floor owes a snapshot of each content aspect (`floors::owe_state`), the purge's re-snapshot duty: one mechanism for "a node that never held these bodies reads as this one". Rejected: forbidding snapshots of state from before the grant (an aspect written before such a grant never compacts again); one snapshot carrying many aspects (compaction indexes one aspect per snapshot).
- **Expiring writes**: beside the whole-state snapshot (carrying none of them, but what only they superseded) the writer writes one expiring snapshot per expiry ahead of an owed body, so at every time the holder reads what history reads, and an expiry brings back what it replaced (`cuts_read_as_history`). Written only for a grant without history. Rejected: bucketing expiries (values end early or late).
- **Records before the grant**: a minting from before the grant is under an epoch the newcomer never opens, so it counts as no carrier and the record goes in a record blob (`Engine::minted_above_floor`). Rejected: the grant's snapshot carrying the record (a second minting is a remint).
- **Edits** carry their original's floor, so an edit after the grant of a message from before shows nothing. Rejected: "an edit whose original is not held lists nowhere" (a chat's default edit purges the original).
- **The setting** is written again under the grant's new read epoch, in the same local transaction as the grant (which is wrapped under the epoch that rotation supersedes); a newcomer holding the grant but not yet the setting reads none until it arrives.
- Tests: osis-engine `rotation::tests_without_history` (one per model shape plus a planted fault per rule); osis `api::from_now_grant_is_kept_until_a_grant_shows_everything`; osis-sync `flows::a_from_now_grantee_reads_the_current_state_and_no_earlier_write`.

## Costs
One integer per history entry and a roles secret per earlier epoch in it; nothing placed again per grant without history. A grant with history writes one box per dropped epoch; a re-add one per epoch its removal listed. Granted without history: one snapshot per aspect holding state (about 0.5 KB plus the state), flat in history, linear in aspects.

## Model (NoHistory.tla, retired)
One thing, one key role, honest admins and hostile parties rotating with any listing and floor; properties NoPast, HonestPast, PriorKeep, NoAbsence, NewReads, Unlocked, `Alike`, `Roster`, ReaddFresh. Every negative control named above fails; details and sizes: core/test/tla/rotation/README.md at `c4f50a4a23^` (Grants without history). Probes failing on accepted cases: X_hostile2_all (a writer's floor-0 epoch after the grant never reaches the newcomer), X_two_strict (two concurrent adds).

Gaps the model leaves (argued, not modelled):
- **Holders**: a party's floor is the least over its paths; the model has single-node parties.
- **Content**: the model has role commits only; the build rests on NewReads (every epoch a holder opens has a floor at least its own) and HonestPast (a part written before a grant without history has a floor below its rotation's n).
- **Hostile n**: a larger n acts as a concurrent grant without history; a smaller one supersedes nothing at or above it.
- **Units and steps**: a history-less holder opens S from its grant's step on, and a walk to an older step must not strand it. Also certificate copies, withdraw, void names (issues/history-less-grant.md).
