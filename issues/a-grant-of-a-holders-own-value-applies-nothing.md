# A grant through the holder's own path of the value it holds writes a commit applying nothing
> Summary: `grant` of a holder's current value, where the writer reaches the target through that holder (node 0 granting its account D admin on a thing D minted), writes a self-removal-shaped unchanged rewrite, which applies nothing (spec/permissions.md §2.3 Self-removal). The commit is kept and sent for nothing. Direction: the writer's check refuses or skips a grant changing nothing.
> Priority: low
> Tags: engine, keys-rethink

Seen in osis-sync `growth::a_released_things_forgotten_commits_leave_no_own_entry`, which used such a grant as its role commit on T until it applied nothing. Untraced: whether other flows (pairing, links) write one.

Not checked since b0dc526ac3.
