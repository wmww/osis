# Role entries opened on their own signature are stored uncharged, whoever signed them
> Summary: A node keeping S unread takes any entry it opens under a held sync roles secret on its own signature, outside the caps, charged to no one when the engine holds it; the engine holds role commits of any validity. So any party holding any earlier sync roles secret of a thing (every current or removed holder, sync holders included) can store unbounded bytes at its stores and readers. Breaks spec/requirements.md (a node that cannot read stores content only with a writer's signature, beyond a small budget).
> Priority: normal
> Tags: security, sync, engine

How (read from the code, no hostile-peer test yet):
- osis-sync `streams::pull` `take_body`, `Holding::Unread`: `Ground::take_unread` (`Engine::take_unread_entry`) opens an entry whose wrap a held sync roles secret opens, any epoch (`opening_secrets_of`: sync has no floors, so every holder holds every earlier one); `Opening::Held { gave: true }` is logged `role: true` with no charge (`entries::count`: role entries count toward no cap).
- The engine holds a role commit whatever its validity (the timeline reads every held grant-class part, spec/permissions.md §6; osis-engine `receive` tests hold a forged removal), so a forged role commit is always `gave: true`.
- Readers log a held commit uncharged the same way, so the same holds at readers, by anyone with a sync roles secret where it was a read one before.
- spec/sync-ids.md §6 Role entries says "one it opens on its own signature ... outside the caps", with no rule on who signed it or whether it is valid.

Wanted: a role entry taken on its own signature counts as free storage only while it gives something valid (or by an author holding a role on the thing at its point); else it is charged to the peer that brought it (spec/sync-ids.md §5 Peer budget), at stores and readers alike. A focused test: a peer serving forged role commits (signed by a non-admin, wrapped under an old sync roles secret) fills only its own budget at a store.
