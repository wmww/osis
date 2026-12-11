# perm's `Changed::purges` has no reader
> Summary: osis-perm computes `Changed::purges` (the scopes of purge requests whose right moved) and notes/perm-paths.md (Purges, `Changed.purges`) says the engine re-judges what each scope covers (`Scope::covers`), but the engine never reads it: purges are judged again by a second route, the requests among the commits whose authors' roles or validity moved (`validity::rejudge`, `retention::purged_aspects`). One route should go.
> Priority: low
> Tags: engine, perm

Cause (checked): the engine's only use was `Core::purges_moved`, filled from `c.walk.purges` in `Core::timelines_changed` and read by nothing (removed by the engine cleanup; it grew for the life of an open). `Scope::covers` has no caller outside perm's tests. The engine re-judges purges on the things whose roles moved (`stale_things`, `stale_under`/`stale_authors` → `authored`) and the commits re-judged whole (`stale_commits`, which `Changed::reached` feeds), then `rejudge_purges` per aspect `purged_aspects` names.

Direction: decide which route is the rule. If the engine's (a request's right is its validity, so re-judging the requests whose validity inputs moved covers it), `Changed::purges`, `Scope::covers` and the perm tests checking them go, and notes/perm-paths.md says so. If perm's (narrower: a scope, not every request on a thing whose roles moved), the engine reads the scopes and drops its by-author purge pass. Either way one test should show a request whose right moves by a cut alone (no author role change on its thing) re-judged.
