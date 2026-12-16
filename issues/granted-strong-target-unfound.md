# A reference to a thing granted but never told of stays wanted
> Summary: A node granted read on U, but never told, does not sync U when a thing it reads references it: it asks, and no peer answers.
> Priority: normal
> Tags: sync, keys-rethink

Test: `promises::repro_a_strong_to_a_granted_thing_syncs_it`, ignored on this issue. Node 0 grants node 1 read on T and U, hands it T alone, and references U from T. Node 0 answers only within an open that covers U (spec/sync-opens.md §4), and node 1 opens nothing of U, not knowing its role there.

Fix: a node wanting a thing opens it on its own proof (spec/sync-opens.md §2), and the peer answers where its roster holds that node. The peer learns nothing new: the node has already named the thing.
