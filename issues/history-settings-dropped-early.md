# The last purge on replace dropped before a body written under it arrives
> Summary: The last setting purging on replace for an AK is kept only while a known commit there is stamped before its end (spec/history.md §3 Settings kept). A node that knows none drops it; a body written under it that reaches the node later (from a store, or a holder met later), replaced after the purge ended under a keep, is shown as history there, while a node holding the purging setting never shows it: purged content shown. Cause read from the rules, not reproduced.
> Priority: normal
> Tags: retention, engine, spec

The rest of settings kept reads only the settings and the clock, so a node holding no body replaced in a setting's interval keeps the setting as long as a holder does. This clause alone reads the headers held.

## Directions
- Waiting: a body written before every held setting waits for the setting (spec/history.md §3 Waiting for the setting, readers too) until a complete pass shows no older one, and a dropped setting whose drop such a body needs counts as missing. Needs a drop of a setting to stand on the bodies held, which the oldest-first rule otherwise avoids.
- Keeping the last purging setting of an AK for good: two settings per AK whose purge on replace ended, but with settings going oldest first it keeps every setting written after it.
