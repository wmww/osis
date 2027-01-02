# A reference too deep to be read still holds its target
> Summary: A hostile writer can hide a strong reference below the depth that a value may have. No read shows it, yet nodes hold and sync its target, so an admin cannot see why.
> Priority: low
> Tags: engine, data-model

The references in a large value are found as if it lay at the top, whatever its own position, so one below `MAX_VALUE_DEPTH` (spec/data-model.md §5) counts. Honest writers refuse such values. Check first whether an app can hand a link into a deeper position.

Direction: each link gets the depth left at its place, and index rows are keyed by content and that depth, as the same content reads otherwise at two depths. Test: such a reference holds no row, and the same content at a shallow position does.
