# A store fetches and deletes one entry without end
> Summary: A world history with no fork and no grant again storms: after a reader is lowered to sync and the admin, offline, removes another sync holder, one node fetches an entry of the thing's kept unit, deletes it, and fetches it again for as long as the connection stands. Untraced. The world driver reaches it at seed 127 of `OSIS_FULL=1` since it grants removed nodes again (the shrunk script needs no such grant and fails with that grant off too).
> Priority: normal
> Tags: sync, tests

Failing assertion (core/osis/src/net.rs:630, from a run): `manual net: a storm: 2001 deliveries this run, 2001 with the clock standing, queued 2`.

Shrunk (seed 127, `OSIS_WORLD_SHRINK=1`, 218 candidates): `driver::replay(127, 4, &[Mint(3), Share(3, 0, 2, Write), Share(3, 0, 0, Read), Lower(3, 0, 0), Share(3, 0, 1, Sync), Offline(3), Advance(3033426), Remove(3, 0, 1)])`. Checked: it fails alike with the driver granting no removed node (the Interim b7813737d3 had) and with `moved_naming` reading the peer's statements of the round before (main before the stub naming fix), so it is neither's.

Seen in the unshrunk seed's trace (`OSIS_NODE_TRACE=all`), not in the shrunk one: the frames of the storm are, on one connection, `Stream { events: [(kept unit of thing 0, Deleted(B))], report: true }` one way and `Fetch` of B with its `FetchReply` (the entry, 8781 bytes) the other, `Applied` between; the fetching node logged `-entry Unit { kind: Kept } B` before the storm. So a node keeping the thing in a blind store judges B both wanted (it fetches) and unneeded (it deletes and says so), each answer making the other due.

Direction: replay the shrunk script with `OSIS_NODE_TRACE=all`; find which judgement deletes B at the fetching node (`record blobs` and `verdict` lines) and which asks for it again (the source's stream showing it added, or a must-hold body).
