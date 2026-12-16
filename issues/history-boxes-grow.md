# History boxes grow with the square of rotations
> Summary: Each rotation writes a history box holding every earlier secret of the role and the name of every departure the thing ever had, and older history boxes are never removed. So a thing rotated n times keeps, sends and opens data in proportion to n squared.
> Priority: low
> Tags: keys, performance, keys-rethink

Checked in spec (spec/keys.md §6 Names, §7 History box, §12: a rotation removes boxes, not history boxes) and code (`osis_keys::rotate_leaving_out`, `removals`). About 40 bytes per earlier epoch and 80 per departure, per box and role. A thousand removals make boxes of about 120 KB each, for read and for sync. A grant or re-seal writes the current one again. The goal (notes/test-scale.md, Scale) lets a thing grow modestly with the role changes on it, not with their square.

## Older boxes
A rotation could remove the history boxes at the epochs whose secret its own box carries, as it does with their other boxes. Then the total is linear. Cost: a holder that missed rotations, and is not boxed at the newest epoch, waits until someone seals to it. Unchecked: a holder granted without history reads by the box at an epoch that a later box may not carry, and an epoch counts as established by its history box.

## Names
Even the newest box names every departure ever, with no reset.
- **Name only what superseded epochs do not cover**: an epoch covers a departure if it names it, or supersedes an epoch that does. It should be sound, as a rotator uses an epoch only once it holds every commit that epoch names. A node missing an old rotation falls back to "not covered" and rotates again. To model first, with concurrent epochs and missing rotations (`git show c4f50a4a23^:core/test/tla`).
- **Name only each holder's last writes** since it last held its most: one or two names per holder that ever left, instead of one per lowering. Check it against the rule for established epochs.

Part of what the keys rethink may replace.
