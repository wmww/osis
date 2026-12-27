# A party whose role ended is told only where it names the thing
> Summary: Two nodes that never met: node 1 still takes itself for a reader of T, node 0 knows its role ended. Where node 0 lists what it names, T is not in the list, so node 1 names nothing and only shows its old grant. Node 0 takes that and answers nothing: node 1 goes on as a reader until it meets another node, or lists itself.
> Priority: low
> Tags: sync

Which side lists turns on who names more (spec/sync-opens.md §4). In osis-sync, `opens::a_party_is_told_how_its_role_ended_at_a_first_meeting` has node 0 name more, so node 1 lists. Without its two further things the test fails with `told`: left `(2, Some(Read))`, right `(3, None)`.

Cause, from the messages of that run: `Opens::told_shown` takes the grants shown and says nothing back. Nothing of T is served, so the harm is that node 1 keeps what it should drop for longer.

Direction: a side shown a role that by its grants ended answers with Ended, as it does to one naming the thing (§6 Telling).
