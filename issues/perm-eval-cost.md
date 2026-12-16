# What an update of the role history costs
> Summary: The walk replays a component's role history from the earliest point an update touches, so many old or void role writes cost their number times the history; opening replays everything; and any role write naming two things joins their histories for good.
> Priority: normal
> Tags: perm, performance, security, keys-rethink

A face of issues/work-grows-past-change.md. Counted in notes/perm-paths.md (Cost shapes).

- **A backdated or forgotten grant write**, or a lowering that applies with drops, replays from there. k lowerings that each drop an early write cost k times the history between. A walk replaying only what read something changed is not built: the simplest right walk wins, and very many role changes being fast is no priority.
- **Opening** gives the walk every held commit again, each header decoded.
- **Role commits taken one by one** cost the square of their number in one component (a node just paired, engine `scale::pairing_a_node`).

**A hostile path joins components.** A role write joins the histories of all the grants on its path, even if it never applies, and components never split. So anyone whose role commits a node holds can join unrelated things, one write each. Nothing reads differently; later replays are longer. If it ever shows: split when the joining write is forgotten, or join only through grants that could give what the write needs.

Not checked since d984529ec3.
