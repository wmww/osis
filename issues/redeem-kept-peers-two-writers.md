# Kept peer rows have two writers and share their hints with redeems under way
> Summary: `Redemptions::forget` writes a link's `p/` row itself (overwriting) where `keep_peers` merges, and `hints` is one map by tid for links and locators under way and kept rows alike, so a kept row and a redeem of the same thing clobber each other's dial hints. Edge cases only; untested.
> Priority: low
> Tags: sync

`peers_kept` is the one rule for kept peers (spec/links.md §2 Kept peers), but in core/sync/src/redeem.rs:
- `forget` puts the link's peers as the whole `p/K` row, dropping any locator peers `keep_peers` merged under K before; its `else` drops `hints[K]` while an older kept row of K may stay wanted.
- `follow`/`follow_locator` overwrite `hints[t]` while a kept row of `t` is wanted, and the `kept` settle removing that row removes `hints[t]` from a redeem still under way (a locator of a thing kept by `joiner_of`, or a link handed again while its old peers are kept).

Direction: `forget` keeps through `keep_peers` (before the `r/` row goes, so a crash between leaves the redeem to run again); keep kept rows' hints apart from those of redeems under way (two maps, `dial_hints` their union).
