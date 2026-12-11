# Engine: history, purge and undo
> Summary: The thing's `retention^.0` settings in the engine (the per-AK setting timeline, leaving history is final, purge on replace by written stamp, settings kept, fetch back, must-hold, rules), signals, gone writes and leftovers, purge requests, waiting parts at expiry or purge, undo's keep check (`retention/history.rs`, `leftover.rs`, `purge.rs`, `pending.rs`, `undo/`).

## Principle
A body is in history at t only while every setting in force since its replacement kept it (spec/history.md §3 In history). Each held valid `retention^.0` body is in force from the `ts` of the write it carries until the next one's; per AK that is the **timeline** (`history::Kept`, a memo of what it read: `Core::setting_timelines`). So leaving history is final: a setting stamped after a body left keeps nothing; one stamped before (heard late or not) may keep it longer; shrinking acts at once. `retention^.0` is an ordinary admin-only aspect, snapshotted, compacted, purged and expiring like any other.

Every judgement reads only the settings, the bodies held and the clock (its latest reading), so nodes holding the same show the same history.

## Purge on replace
A body with a dead write stamped below the end of the last setting purging on replace for its AK (the next setting's `ts`) is under purge on replace (`Kept::purge_end`, `bounds::written_of`).
- "Written before", not "replaced before": a write's stamp is fixed, when it was replaced depends on what a node holds; a node lacking the earliest replacer dates later (held-model Rule::PurgeByReplaced, a negative control). A snapshot is judged by the oldest of its dating dead writes.
- Nothing is carried from one setting to the next: a node must hold the purging setting itself. One holding a later setting but not the purging one shows what its timeline says (held-model purged_content_never_shows: the property is stated for nodes holding the setting).
- Before the first held setting none is in force: a body replaced then is never in history.

## Settings kept
A replaced setting is kept (`history::setting_kept_until`, read by `bounds::kept_until`) for good while an older valid setting is held, so settings go oldest first and the timeline never has a gap (a dropped middle setting would read as its predecessor in force over its interval). The oldest is kept until a body replaced just before the next setting's `ts` would leave history (`Kept::end_kept`, the latest any body replaced in its interval leaves), under each AK a held setting names and the default; and for good while it is the last purging setting of an AK with a known commit there stamped below the end.
- The bound reads settings and the clock, never which bodies are held: a node holding none replaced in an interval keeps the setting as long as a holder does, so a body arriving later is judged alike. Under keep-for-good entries every setting is kept, as the history it dates is.
- Gap left: the purge-on-replace clause reads the headers held (issues/diverged-while-held.md, A purging setting dropped before a body written under it arrives).
- An older setting arriving after a younger one dropped makes the younger's drop stand no more (`retention::drops`): missing, fetched back.
- An older setting that is never covered keeps every younger one.

## Fetch back and bodies not held
- A drop as covered keeps the part's replaced-at and oldest dead write (`Dropped::dated`, judged while held: no earlier than the truth) and stands only while out of history by them (`retention::drops`). A setting change judges every covered drop of each aspect again (`retention::settings_changed` → `uncover`): one back in history is missing, fetched from any source showing it, judged on arrival. A part dropped live stands while past what keeps it while live; one dropped where no setting kept history for its aspect (`Dating::Undated`, no date judged there) as if replaced when it dropped, or live, whichever keeps it longer, so a setting heard late stamped before it dropped fetches it back.
- A valid part missing here has no date: bound as if replaced now (`bounds::live_keep`), so no cover drops it before it arrives. An unanswered one is forgotten with its header after a complete pass (`sync::missing`); a holder met later shows it again as one never received.
- The header of a dropped commit stays while forgetting would change a read or some source shows an entry of it (`sync::read::judge::local`: own store, own tombstone, a source's stream).

## The setting in the engine
- One door: `history::of(core, tid, ak) -> Kept` (the timeline and purge end; `ROLE_KEEP` for role-class and `addenda.0`). A setting's arrival, flip or drop marks its thing (`Core::settings_due`), and `settings_changed` judges each aspect again at the transaction's end: whether it is dated (rows and a cursor) and the compaction trigger's weighing. Every verdict reading the setting (covered drops, purge on replace, the cursor) reads it through `history::of`, so it moves by itself. Cost: the bodies that move plus O(log) per aspect, no body read; the covered-drop re-judge is O(the aspect's commits), a rare path.
- Bodies leave in replaced order under any timeline (`leaves_at` is monotone in replaced-at), so one cursor per aspect stays (`leaving`). Where it stands is a verdict (`leaving::judge`: the last place that left by the setting now and the memo clock, walked from the cursor held), so the clock passing a place moves it with no timer; the act tells each place it passes.
- The wire carries no history: a part carries its purge-by alone. The writer fills a write's expiry from the setting, refuses a replace under `final`, refuses a fire no setting keeps.
- A thing has history only where a setting is written, usually at creation (chat and kit write one; a plain `osis create` promises none). Without one nothing is undoable.
- In every store the setting is the promise: a body in history is must-hold whoever's snapshot covers it, so a new unit or a node that lost its copy gets it again; out of history a covered body is may-hold.
- Lost-access `retain` for an ended timed grant is the grant's own (`Grant::retain`), so a later default changes no earlier ending.

## Rules
1. Leaving history is final; a setting heard late reaches back only to bodies still in history when it took force, and those are fetched back.
2. Admins may always purge: purge-by is `admin` (default), `author_or_admin` or `writer`, the setting's own included; no per-write keep-forever.
3. Purge on replace is one way: content written while it was set never becomes history at a node holding that setting (model-checked).
4. Out-of-history bodies drop under any valid writer's cover: data nobody promised is not kept for good.
5. Who-may-purge, `final` and the expiry default are writer defaults, not validity rules: a commit is valid with what it carries.

Security: keep is promised only by nodes holding the setting. Beyond purge an admin can only shorten windows; a setting stamped late keeps only what was still in history then.

Model: the retired held-model's thing_history.rs (`git show a3678cccca:core/test/held-model/README.md`) checked the judgement and its negative controls over every small world and random larger ones (purged content never shows, leaving history is final, kept while live, concurrent admins). Not modelled: covers and rights, validity flips of settings, settings kept, fetch back; the engine's `setting::` hand tests cover a setting heard late around covered drops.

## Signals (spec/history.md §7)
A signal's body is in no state, so nothing covers it: it is replaced when written and kept to its keep bound under its AK's entry. Past the bound this engine drops it (at apply, at its place leaving, or by `T_KEPT`), needing no compaction. Convergence with a node that keeps it: reads judge by the bound from the header; no copy past the bound is taken; nothing makes it missing again.

## Leftovers
A gone write (expired, purged) has no effect on the read (spec/crdt.md §4.7): it is removed from every held body and every arriving copy, so every node reads the same whatever it held or when.
- A body a gone write reaches loses that write: left with no write it drops as gone; still holding others' writes (a snapshot's copies) it is held as its leftover, a body for readers, none for sync.
- Invariant (`strip_leftover`, the one strip of purge, expiry and arrival): no held body holds a listed write, none loses one not listed. The gone list `v/` is the one join-time predicate; deriving it per join would walk the aspect.
- **On a purge's fall** a part whose own writes were gone counts as never received: its writes leave the list, it is missing, the aspect is rebuilt and the node refetches. A body stripped only for carrying copies stays held without them; while a list entry its strips took is off the list it is **short** (`Engine::part_short`): read as held, fetched by sync, replaced by a whole copy. Making it missing instead lost the other writes the snapshot covered. Expired writes never leave the list.

## Purge requests (`retention/purge.rs`)
- Two questions: does the request name a delta (an item on its aspect reaches it, stamped before the request), and has it the right? The right as judged along the path it states (`holds_right`, notes/perm-paths.md Purges: a backdated request by a removed admin drops nothing), which what a request drops follows; and `authors_could`, by roles at any time, for what must not turn on arrival. A header never names role-class deltas.
- Requests are listed before their commit joins, so later deltas are purged on arrival and a body killed by the request's own commit is purged, not dropped.
- **A role change flipping a verdict** (`rejudge_purges`): a re-judge looks at the aspects named by requests among the re-judged commits, rebuilding each aspect once (a rebuild per request was O(requests x bodies)).
- **Re-snapshot**: a node that dropped as covered the body a purged write replaced takes no copy of it again, so only a writer still holding it brings that value back. A node with write owes one where the request stood on a delta that may bring something back (the state holds a write of it, or its part is missing), kept as a durable local row `ro/` while it waits (a table, `retention::resnapshots`, writes it at the end of the transaction where it may, skipping where a valid snapshot the purge left whole covers every named body). Hence spec/overview.md's convergence clause "once a writer of that data has synced": keep it while a node may drop a covered body a purge could revive. Rejected: purging writes out of every state (trades this for the larger invalid-delta loss); fetching purged bodies to form leftovers (races the purger's deletes; the re-snapshot is the repair anyway).
- **Named by stamp** (spec/history.md §8 Without the header): an item names a commit's `(ts, own source)`, never its ID, so a node that forgot the header still finds the copies; purge-by and author come from each snapshot's facts. Facts are the snapshot writer's word: a cover counts only if it states what the body does, a left-out fact read as narrowest, and a request must stand under each held snapshot's facts, so a lie never widens a purge (it can block one at nodes without the header). Rejected: the request carrying the named commit's facts (the purger could erase others' compacted writes); keeping headers of every live covered write (undoes compaction).
- **A forgotten commit's name** (`retention::names`, rows `fn/`): forgetting a commit with value-carrying writes or writes in a keyed map record (each holds the key) keeps, per aspect with a held snapshot carrying them, its stamp, class, author and expiry, so a purge by ID still resolves and judges. It goes with the last snapshot carrying such a write, or at the commit's expiry, so names stay bounded by live writes carried. A node that never held the header refuses a purge by that ID. Rejected: signed headers or ID → stamp maps carried beside snapshots (unbounded on long aspects, or the snapshot writer's uncheckable word).
- A purge that dropped a permanent delta is noted (`z/`): a new node needs the request to hold the copy as purged.
- **Purged commits are forgotten** once nothing of them is listed or known (spec/history.md §13 Listed parts), else each write-purge-delete round left a header for good.

## Waiting parts at expiry or purge (`retention/pending.rs`)
- Expiry: a part pending at its expiry goes at T and counts as never received; before anything reads a stored pending copy its parts past T go, so ticks don't matter.
- Purge: a pending part a held request names loses its writes; once its thing's record is held it is stripped and kept as the part's leftover, so every arrival order holds the same state. A waiting snapshot part carrying a listed write is stripped alike, its carried bound decoded once while it waits. A part with a page away goes at once and is fetched again if the request falls.
- A purge waits for the record it needs: a part whose thing's record is away pends with its commit and a request naming it pends alike: purge is prompt only once the node holds what checks it.
- sync forgets an expired or stripped part's blobs at once (`Engine::spent_copy`).

## Undo (`undo/`; spec/history.md §14)
- Each part an undo reverts must be kept by the current setting at the undo's `ts` (`bounds::setting_keeps`), so no node's compaction or timing changes the answer.
- Pre-state (`kept_before`): the held valid parts before the target that are live or within their bound, joined only where the undo reads, found through the per-aspect undo index, so a check is flat in history.
- Replaced content kept (`replaced_kept`): every valid part before the target is in kept history, or would be kept counted from the target's `ts`, or a kept part supersedes it (a later root reset or a snapshot whose tables reach it). An unkept part the target did not replace blocks too, since judging its body would depend on whether it is still held: one untyped write with no history on a map blocks restoring undos there until a kept snapshot follows. Lifting that needs writes to record what they overwrote (a wire change).
- Forgotten commits leave their `ts` per aspect (`f/` rows), blocking unless a kept reset is later; the mark goes with the last held body an undo could revert, so releasing everything leaves no mark. Forgetting may narrow what undo allows, never widen it; keeping more to excuse the part would be a lasting trace (notes/deletion.md).
