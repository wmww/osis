# Dogfood on main: what the recipe and script get wrong
> Summary: notes/dogfood.md and tools/dogfood-member.sh do not work on main (bf9d534d3): `contact show`/`contact import` are gone (contacts are by link), and the shared node's `hold CHAT K` never makes it sync either (it must redeem the two locators). With those steps replaced, the local channel works: join by link, posts both ways, offline and back, kick, restarts, the app joining by pasted link.
> Priority: normal
> Tags: cli, tools

**What fails as written** (local run of the recipe, three stores and the app on loopback, `--no-lan`):
- `contact show` (host step) no longer exists. Contacts now go by link: the shared node runs `contact link`, the channel's admin `contact add`s it and gets the shared node's account, then `chat relay CHAT ACCOUNT`.
- `accept` (`osis hold CHAT K` on the shared node) leaves it with neither unit: its `status` lists neither and joiners time out. What works: the admin runs `link locator CHAT` and `link locator K`, and the shared node runs `link redeem` on each (as `osis-chat` `a_member_joins_and_syncs_through_a_relay_holding_from_its_node_thing` does). Whether a held strong alone should be enough is issues/granted-strong-target-unfound.md.
- `chat relay` exits 0 at once now (the note says exit 6 until the shared node holds).

**Blocked now**: the contact step fails: `contact add` exits 6 `Stranded` (the redeemer left out by the sharer's rotation and sealed only later, issues/honest-runs-notify.md), so the rewrite below waits on it.

**Shortest path**: rewrite tools/dogfood-member.sh `host`/`create`/`accept` as above and notes/dogfood.md's steps 3-5 to match; then the bugs a user hits first: issues/join-through-shared-node-slow.md (a join can fail its timeout), issues/honest-runs-notify.md (warnings on every contact link). Pairing a second node in this setup is impossible without LAN or a direct address (issues/pair-unfinished-leaves-a-node.md, issues/p2p-own.md); dogfood with one node per member does not need it.

**Why no test caught it**: nothing runs the recipe or the script; the CLI test `commands_run_through_the_daemon_plan_cli` runs each command once but not the recipe's sequence across stores, so a removed command or a step that no longer has its effect shows only by hand.
