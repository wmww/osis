# Where the bugs come from
> Summary: Study of 200 random closed issues: about half the product faults were wrong rules the code followed; no one demand of the model dominates; removal has the widest reach.

**Answer.** No single demand of the model explains the bugs. The widest is taking a role away: 46 of 125 product faults (37%) need a removal or lowering to happen at all. Your five model explanations (a to e) together touch about half the product faults and are the main cause of a third. The broader pattern: **in about half the faults the code did what the rule said, and the rule was wrong**, by my reading often where two rules met. More than half of the fixed faults came from a recent rewrite or fix.

## Sample
2,187 issue names were deleted and are not live at `914afd08b5` (2,342 ever filed, 156 open). I drew 200 at random (seed 20261215), in proportion to each week's closings. 22 were merges and 5 renames, not closings; 25 were features, questions or cleanup. That leaves **148 faults: 125 in the product, 23 in tests or tools**. Brackets are 95% sampling ranges; labelling error is extra.

**What was at fault:** the rule or spec 69 (47%, 39-55); the code, with the rule right, 43 (29%, 22-37); a test, test model or tool 23 (16%, 11-22); cost, a right result with too much work, 13 (9%, 5-14). My first reading gave 56 rule and 56 code; I moved 13 to "rule" because their fix also changed what the spec requires. So the rule was wrong in 45 to 55% of product faults.

## Causes, as they came out of the data (125 product faults; the top ones are too close to rank)
| Cause | Count | Examples |
|---|---|---|
| Keys after a change of holders | 20 | A writer who could not see inside a holder rotated without end (`rotation-uncoverable-loop`). The commit giving a left-out holder a key was encrypted under that key (`pairing-rotation-sync`). |
| Deleting content that also merges | 16 | Purge missed copies in commits still waiting to apply (`pending-purged-values-kept`). Dropping a replaced part lost what others wrote into it (`superseded-drop-loses-others-writes`). |
| Two nodes disagreeing on what was sent or is awaited | 16 | A reader noted an entry as received before holding its content; a crash then lost it (`no-host-holders-diverge`). |
| Judging roles and forks | 13 | "Left, then invited back" counted as a fork and made the thing pending for others (`regrant-after-a-leave-is-a-fork`). |
| The same fact kept in two places | 13 | A cached copy of keys missed some entries (`secrets-patch-stale`, filed again as `secrets-read-stale`). |
| Judging or serving with part of the data | 11 | A node fetched an entry it could not open, dropped it, and repeated for ever (`world-store-fetch-delete-storm`). |
| A verdict changed after something relied on it | 9 | A removal voided a compaction snapshot after the parts it covered were deleted (`cover-deleted-part-pends`). |
| Hostile input not bounded 10, work growing past the change 9, ordinary bugs and tooling 8 | 27 | Half-sent messages could fill memory (`server-read-buffers`). |

## The candidate explanations
| | Main cause | Involved | Verdict |
|---|---|---|---|
| (a) Role judgement taken back | 11 | 37 | Real, the widest of a to e. Too narrow as worded: often a removal was mishandled with no verdict changing. |
| (b) Timestamps of the judged party | 8 | 9 | Few faults, though large designs exist because of it. |
| (c) Roster under keys it controls | 4 | 6 | Rare; mostly from the accounts' own key chain, since deleted. |
| (d) Keys through holders with holders | 12 | 14 | Real, but under half of the key faults (9 of 20). |
| (e) Blind stores judging unread data | 7 | 10 | Real, small; none in the sample before week 46. |
| (f) Hand-kept derived state | 13 | 18 | Real, and not caused by the model. |
| (g) Ordinary bugs from rewrites | 6 | 12 | **Fails as worded**: rewrites brought many faults, but about half were wrong rules, not slips. |
| (h) Tests and models wrong | 21 | 22 | Real: one fault in seven. |

Counts are out of 148. Of the 125 product faults, a to e are the main cause of 42 (34%) and involved in 58 (46%, range 38-55). **They leave out** most content-deletion faults, most sync disagreements, cost, and derived state.

## Rewrites, and why issues open as fast as they close
- Of 105 fixed product faults I trace 45 to a rewrite, 14 to an earlier fix, 16 to a first build and 23 to older code; 7 are unclear. This rests on commit titles, issue text and line ages (56% of replaced lines were under 3 days old, against 34% of their files).
- Over all closed issues, half lived under 4 hours. 28% of closing commits also filed an issue; those hold a quarter of all issues ever filed. The list is largely a work log, so its opening rate measures searching as well as faults.

## Week to week
The mix moves with the work: content deletion early, sync in its rewrite week (46), keys in 47-48. Wrong rules are 47 to 53% until week 48, then 8 of 25, too few to call a trend. a to e are involved in 34 to 43% until week 48, then 17 of 25: more than chance would usually give, but noticed after looking, and while new random tests of removing and re-granting nodes were finding much of it.

## What this means for the choice
- **Change the model:** reaches at most about half the product faults, and only if all of a to e went away. Simpler removal has the widest reach.
- **Restructure:** keeping each fact in one place reaches about 10%.
- **Neither** directly addresses wrong rules. Checking each new rule against removal, expiry, partial data and restarts before building it would aim at them; the data does not show that it would work.

## Limits
- **Labels:** I labelled 30 again: fault type agreed on 25, cause 28, candidate 27, all three 25. One reader, one session, so **not truly blind**: a best case.
- **Reading:** for most I read the issue and closing message (long ones cut), not the full code change. "Needs a removal" was labelled once, after seeing the data.
- **The 156 open issues are not here.** Many hard ones were merged into open umbrella issues, so the hardest causes are probably undercounted.
- Counts are not severity or effort, and nearly all faults were found by agents and tests, not users.

Beside this report: `issues.csv` has the labels and cause of every issue.
