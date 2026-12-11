# A reader lowered to sync drops at once, with no pass
> Summary: spec/keys.md §15 (When it learns it) keeps a node that lost read syncing until a complete pass of the thing's units ends; a reader lowered to sync drops at once, since `Engine::read_ids` lists read units only. Waiting on its stub thing unit instead loops drop and refetch on a pending grant's reading-only secrets: the fix needs a decision on when reading-only secrets count as a loss.
> Priority: normal
> Tags: engine, sync

Checked: `read_ids` returns nothing for `ThingSync::Unread`, so `lost_passed` is true as soon as the lowering applies. The fix is to wait on the units the node opens of the thing (`ThingSync::opened`: the thing unit, followed as a stub; the kept unit never has a pass noted, `note_complete_pass_now` keeps passes for opened units only). Its test is `flows::a_reader_lowered_to_sync_drops_after_a_pass` (ignored on this issue; it passes with that change).

Why it is not landed: with that change, world seed 52 (`OSIS_FULL` range, with the driver's regrant Interim taken out) never reaches quiet. Checked with a probe in `Life::drop_lost`: a lowered node holds `sync[1,2]` and reading-only `read[1?,2?,3?] write[..?]` from a pending grant again. `judge` counts the reading-only ones as a loss because checked sync secrets are held (spec/keys.md §15: reading-only secrets are no loss only "while the node holds no other secret of it"). The drop strips the pending commit's `secrets.0` part (`retention::forget`, not sealed: `boxes_kept` keeps only some), sync fetches it again on the next pass, its boxes are read again, and the thing is lost again, once per pass. Dropping at once (today) avoids it only by dropping before the grant arrives.

Two directions, the second likely needing no spec change:
- A reading-only secret gives no role and opens no applied content (content applies only where the node closure reads it), so it could count as no loss while its source commit pends, whatever else is held, and go with its source (`forget_unchecked`). This changes the spec's carve-out (tess-call).
- At a drop, seal every pending `secrets.0` part it strips on the lost thing (`apply::keys::sealed_key`), not only those `boxes_kept` keeps, so a refetched copy is never read for reading before it applies (spec/keys.md §15: "The node reads nothing from them before it applies"); the seal goes when the commit applies or is dropped (`forget_unchecked`). Check that an applied regrant still gives its boxes.

Chosen (coordinator): the second direction (seal every stripped pending `secrets.0` part); no spec change.
