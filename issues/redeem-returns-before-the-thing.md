# A redeem returns before the thing is here
> Summary: On loopback, a direct `chat join LINK` (no daemon) exited 0 and the next command on that store, `chat post CHAT`, failed `UnknownThing` on the chat; a `sync` and a second post then worked. `Osis::redeem` promises a read after it cannot confuse "not here yet" with "absent". Seen once; untraced.
> Priority: normal
> Tags: sync, osis, cli

**Seen** (by hand, on the pairing/re-seal work's tree): the dogfood setup on loopback, `--no-lan`, the shared node H serving, Alice's daemon dialing H, H holding the chat and K by their locators; a fresh store B, `osis --no-lan -s B --dial H init`, then `... chat join LINK --timeout 120s` (exit 0, prints the chat) and at once `... chat post CHAT TEXT`: `error: unknown thing` (exit 3). Through a daemon (tools/dogfood-member.sh `join`, then a post) it did not show.

**Untraced**: the wait resolves once the target's record is held and this node holds a role on it (`share.rs` `redeeming`: `exists` and `node_role`); what the post's write found missing is not known (its `UnknownThing` may come from another check than the record's).

**Direction**: replay with `-v` on both commands and find which check fails; the wait should cover whatever a write or read right after needs.
