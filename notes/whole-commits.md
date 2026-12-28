# Whole commits
> Summary: Why a commit travels as one blob with a section per thing, one per time its deltas end, why its parts wait alone, how a part is stripped from a stored blob, why sections of things not held stay sealed.

A commit is one blob per time its deltas end (nearly always one), with a section per thing under that thing's read secret, shared by every unit it is in (spec/wire.md §4, §5).

## One blob for every reader
- **Why**: with a blob per reader, applying a commit at once meant guessing whether the other part was still coming or had left for good. The header already tells every reader which things a commit touched. The cost: a blind store keeping two units learns that one blob sits under both.
- **One expiry per blob**, in the clear, so every store drops it whole, unattended. Deltas of one commit ending apart go in a blob each: a **body** each (engine `sync::BodyId`), which sync judges, logs, asks for and counts held elsewhere alone. Splitting the write into several commits is worse: one could turn invalid or be undone alone.
- **A part waits alone** for its thing's record or its pages, while the rest applies, and so do the blobs of one commit. Otherwise a store withholding one thing's record would hold another thing's part back. So during a first sync one thing's part may show before the other's.
- **A unit's body is a copy of its own**, sealed for that unit, only where its readers cannot open every section they should read (spec/sync-judgement.md §1): role parts on other things, and a thing whose key derives from a mint admin outside the sync unit.

A value may be of any size, as nothing lists its blobs. One commit's own blob (8 MiB) holds about 150,000 changes on one thing, or about 6,500 things. Tess judged that ample: do not split commits across blobs.

## Strip
A node's own store holds one blob per unit and body: the parts it still holds, plus sections it cannot open.
- **What strips**: a part purged or destroyed; and a part covered under purge on replace, once a held snapshot reaches it by its tables. A cover without purge on replace strips nothing: a new reader takes the part and judges the cover itself. **Invalid is no reason to strip**: the stored blob is where the part comes back from.
- A snapshot's tables list every commit its writer holds with a part on the aspect, not only those with a write left. Otherwise a new reader counts a stripped part as never received, for good.
- **The rewrite is one act**: the new blob is logged, then the old entry leaves. At a source, a writer deletes the old blob only once the source shows every remaining part elsewhere, and a snapshot for each part stripped as covered.
- Two blobs of one commit settle on one by a fixed order, so readers that rewrite at once do not delete each other's. **A section nobody here can open is kept only if every blob of the commit this node opened has it**, or two strips made by nodes apart never meet.
- **Covered parts are no blob's alone**: nodes date a replacement by the bodies each holds, so one may delete what another still keeps. Letting the second log it again loops for a day, so a deleted covered part stays out. The cost: a blind store may keep less history than was promised, until a node holding it logs it again.
- Open: issues/covered-drop-final.md, issues/strip-behind-a-gap.md.

## Sealed sections
A section opens only where the node holds its thing, or where it is a role section (spec/sync-judgement.md §1). Having the secret is not enough: opening a thing merely readable let purged content be kept for good, as the purge request never reaches a unit the node does not sync. The record of a thing not yet held is taken alone from its section, since the thing cannot be entered without it.

Someone who may purge a part but cannot write a unit cannot strip its stored copies. They wait for a writer of that unit.
