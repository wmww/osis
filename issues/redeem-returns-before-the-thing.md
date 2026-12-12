# A redeem returns before the thing is here
> Summary: On loopback, a direct `chat join LINK` (no daemon) exited 0 and the next command on that store, `chat post CHAT`, failed `UnknownThing` on the chat; a `sync` and a second post then worked. Likely cause: the redeem's wait counts the role the link key L gives, which holds before the join is written.
> Priority: normal
> Tags: sync, osis, cli

**Seen** (by hand, on the pairing/re-seal work's tree): the dogfood setup on loopback, `--no-lan`, the shared node H serving, Alice's daemon dialing H, H holding the chat and K by their locators; a fresh store B, `osis --no-lan -s B --dial H init`, then `... chat join LINK --timeout 120s` (exit 0, prints the chat) and at once `... chat post CHAT TEXT`: `error: unknown thing` (exit 3). Through a daemon (tools/dogfood-member.sh `join`, then a post) it did not show.

**Likely cause** (read, not replayed): the wait resolves once the target's record is here and `node_role` gives a role on it (core/osis/src/share.rs `redeeming`). `node_role` counts a held link key L (core/engine/src/rotation/lost.rs: "itself, a held link key"), so a share link's redeem resolves as soon as L's claim reads the target, before the join and its strongs in the joiner's `holds.0` (spec/links.md §2) are written. The process exits; the next one holds the chat by no strong (the link alone holds nothing, spec/sync-set.md §4), so the post finds no thing.

**Direction**: confirm with `-v` on both commands; for a share link, resolve once the join is held (the joiner's grant on K and its strongs), not on a role through L.
