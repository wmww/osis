# A grant held back lets a later may-grant grant apply
> Summary: A node holding a role commit without its `roles.0` part reads a later may-grant grant to the same actor as applying, where holders of the part read it as applying nothing; a follower then counts keys and writes of that actor that holders do not.
> Priority: critical
> Tags: security, perm, keys, sync

A may-grant grant applies only to an actor with no current grant (spec/permissions.md §2.3). A node that holds the earlier grant's commit as a header alone does not know it grants that actor. Undecided (spec/commits.md §4) covers a part that fails while a held-back part may be why; nothing covers one that applies while a held-back part would stop it.

**Case** (core/test/tla/keys/log_counts.py, `untold`): on actor M an admin grants D sync; G, a writer that may grant, grants D write, concurrently or not knowing; D rotates M. Holders: G's grant applies nothing, D holds sync, its key does not count. A follower served the first commit without its part (a server holding it back; D itself, showing only what suits it): D writes, its key counts. The two disagree on M's current keys, so writers of a thing above seal to different keys and rotate against each other until the part comes.

It gives D no more than G could give it, and ends when any source hands the part over. Found by the model and by reading; no engine test shows it yet.

**Direction**: a may-grant grant is undecided while a role commit of its thing, held without its part and ordered before it, may have granted its actor. That needs the header to say whom a commit grants, or every such commit counts: with grants shown only once used (notes/priorities.md), most stay headers for good, so the header must say it in a way only those shown the party can read. The design is with the coordinator of the keys branch.
