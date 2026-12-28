# A party whose role ended is told only where it names the thing
> Summary: Two nodes meet for the first time: node 1 still takes itself for a reader of T, node 0 knows its role ended. If node 0's list leaves T out, node 1 only shows its old grant, node 0 answers nothing, and node 1 keeps what it should drop until it meets another node.
> Priority: low
> Tags: sync

Cause checked by the messages of osis-sync `opens::a_party_is_told_how_its_role_ended_at_a_first_meeting`, which has node 0 name more so that node 1 lists (spec/sync-opens.md §4); without that it fails. `Opens::told_shown` takes the grants shown and says nothing back. Direction: a side shown a role that by its grants ended answers with Ended, as to one naming the thing (§6 Telling).
