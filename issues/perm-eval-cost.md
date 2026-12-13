# Evaluating the role timeline: what an update costs
> Summary: The walk along stated paths replays a component's role history from the earliest key an update touches (a backdated or forgotten grant write, a lowering applying with drops); k lowerings each dropping an early write cost about k times the history between; an open rebuilds the whole walk from every held commit's header; and components never split, so any author whose role commits a node holds can join unrelated things into one component.
> Priority: low
> Tags: perm, performance, security

A face of issues/work-grows-past-change.md.

Cost shapes and their count tests: notes/perm-paths.md (Cost shapes, Counts, The query layer and the engine).

- A backdated or forgotten grant-class part, or a lowering applying with drops, replays its component from the earliest key touched; a walk replaying only the parts whose step reads something that changed is not built: the simplest correct walk wins, and a very large number of role changes being fast is no priority.
- k void lowerings at the end of a chain of k grants cost k² setters read.
- A restart judges again every void lowering after its earliest drop (spec/validity.md §1.4), each its audit and `keeps` check: v void lowerings of a hop n parts rest on make each restart over them read about v·n parts, a party with admin writing both (audited 1k at n = 100, v = 10; 100k at n = 1000, v = 100). Direction: judge a void lowering again only where a drop since reaches its audit or its path's setters.
- An open gives the walk every held commit again (`index::update_timelines_loaded`), from each header (decoded at open for its view).
- The query layer's `edges_at(point)` reads every applied write at or after the point; `tenure_since_all` and `roles_ever` read the whole log.
- So a component of k role commits taken one by one costs O(k²): a node paired into an account, on its first sync (engine `scale::pairing_a_node`), judges grants for key access (`keyless_in` per update), walks roles and writes held-writes pages (each grant a death on A's `secrets.0`), each linear in A's holders per role commit.

## A hostile path joins components for good
A part joins the grants it touches that a held part sets: its own and its path's (a grant nobody sets joins nothing). A part whose path cannot give it its role (a grant set to none, a hop on an unrelated thing's set grant) never applies, yet joins all the same, and components never split (notes/perm-paths.md, One definition; Scale). Cost only, no reading changes (`Paths::single`, everything in one component, reads alike: `single::paths_components_agree_*`): a merge moves the smaller side's entries, and afterwards a replay on one side replays the joined history after its key. Who can: any party whose role commit a node holds (a role commit is kept whatever its validity: spec/history.md §10 Invalid deltas), one write per join. To fix, if it ever measures: split a component when the part joining it is forgotten, or join a part only through the grants its step can read as giving its need.
