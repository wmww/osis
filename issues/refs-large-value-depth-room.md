# The reference index counts links nested too deep to read
> Summary: A large value's links are read at full depth whatever its own position, so a link too deep to be read (spec/data-model.md §5) still counts as a reference, and a hostile writer can make a node hold a target no read shows.
> Priority: low
> Tags: engine, data-model

Honest writers refuse such values. Check first whether an app can hand a link into a deeper position.

Fix: positions carry their depth. Each link gets the room left at its place (`MAX_VALUE_DEPTH` less its depth), and index rows are keyed by content and room, since the same content reads differently at two depths. Test: such a link holds no row, and the same content at a shallow position does.
