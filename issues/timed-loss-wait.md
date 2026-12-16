# Own writes held nowhere else when a timed role is lost
> Summary: A node whose role expired keeps its unsent writes for up to `LOST_HEARD_WAIT_MS` (90 days), then drops them, though a peer that heard of a renewal would still take them.
> Priority: low
> Tags: engine, sync

spec/keys.md §12, By an `until`. Fix if convenient: keep its own commits as it would in a blind store, to give to a peer that shares the thing later. The drop would then erase what the node read and nothing it wrote, and the picked time would go.
