# Whole commits
> Summary: Why a commit travels as one blob with a section per thing, one per time its deltas end, why its parts wait alone, how a part is stripped from a stored blob, why sections of things not held stay sealed, per-unit copies, sizes.

## One blob for every reader
A commit is one blob per time its deltas end (nearly always one), with a section per thing under that thing's read secret, shared by every unit it is in (spec/wire.md §4, §5).
- **Why**: with a blob per reader, applying a commit at once meant guessing whether the other part was still coming or had left for good. The header already tells every reader which things a commit touched, so arriving whole shows readers nothing new.
- **Cost to privacy**: a blind store keeping two units learns that one blob sits under both. A blob per unit would hide that, at a send and a fetch per unit.
- **One expiry per blob**, in the clear, so every store drops it whole, unattended, and learns only that two blobs end apart. Deltas of one commit ending apart go in a blob each: a **body** each (engine `sync::BodyId`), which sync judges, logs, asks for and counts held elsewhere alone. Splitting the write into several commits is worse: one could turn invalid or be undone alone. The cost is the header once more per expiry. What a header says of ends is asked in three ways: `Header::ends` (this delta), `blob_end` (a blob of these), `Header::last_end` (the lists' own blobs).
- **A part waits alone** for its thing's record or its pages, while the rest applies. Otherwise a store withholding one thing's record would hold another thing's part back. So during a first sync one thing's part may show before the other's.
- **So do the blobs of one commit**: nothing holds one back until the others come, as the header cannot say whether they still exist. They are logged together and share a fetch order, so an honest source gives them in one step (osis-sync `deletes::an_ended_part_is_unrecoverable_beside_one_that_lasts`). A blind store that withholds one shows its readers the rest; with one blob it could only withhold the commit.
- **Purge is per part**, by rewriting the blob. Roles are per thing, and compaction needs the rewrite anyway.

## Per-unit copies
A unit's body is the shared blob where the unit's readers can open every section they should read. Otherwise it is one copy sealed for that unit (spec/sync-judgement.md §1). That happens:
- for role parts on other things, whose sealed keys are what gives these readers that thing's secrets;
- where a thing's key derives from a mint admin outside the sync unit, or from a destroyed one. This can start after the shared blob was logged.

## Strip
A node's own store holds one blob per unit and body: the parts it still holds, plus sections it cannot open.
- **What strips**: a part purged or destroyed (at an expiry the whole blob goes); and a part covered under purge on replace, once a held snapshot reaches it by its tables. The second is marked in the commit's record for good.
- A cover without purge on replace strips nothing: a new reader takes the part and judges the cover itself.
- **Invalid is no reason to strip**: the stored blob is where the part comes back from.
- A snapshot's tables list every commit its writer holds with a part on the aspect, not only those with a write left. Otherwise a new reader counts a stripped part as never received, for good.
- **A part never received drops as covered** like a held one, judged by the snapshot's tables alone.
- **The rewrite is one act**: the new blob is logged, then the old entry leaves.
- At a source, a writer deletes the old blob only once the source shows every remaining part elsewhere, and a snapshot for each part stripped as covered.
- Two blobs of one commit settle on one by a fixed order, so readers that rewrite at once do not delete each other's.
- **A section nobody here can open is kept only if every blob of the commit this node opened has it.** Otherwise two strips made by nodes apart never meet.
- **Covered parts are no blob's alone**: nodes date a replacement by the bodies each holds, so one may delete what another still keeps. Letting the second log it again loops for a day, so a deleted covered part stays out. The cost: a blind store may keep less history than was promised, until a node holding it logs it again.
- Cost: one encryption and one delete per source, each time parts leave at separate times. Content purged or replaced beside content that stays, in one write, pays it.
- Open: issues/covered-drop-final.md.

## Sealed sections
A section opens only where the node holds its thing, or where it is a role section (spec/sync-judgement.md §1). Having the secret is not enough. Opening a thing merely readable let purged content be kept for good, as the purge request never reaches a unit the node does not sync.
- The record of a thing not yet held is taken alone from its section, since the thing cannot be entered without it.
- An entry with a sealed section is opened again when the thing is held or its secrets grow.
- Someone who may purge a part but cannot write a unit cannot strip its stored copies. They wait for a writer of that unit.

## Sizes
A value may be of any size, as nothing lists its blobs. One commit's own blob (8 MiB) holds about 150,000 changes on one thing, or about 6,500 things. Tess judged that ample: do not split commits across blobs. Work is linear in the things a commit touches.
