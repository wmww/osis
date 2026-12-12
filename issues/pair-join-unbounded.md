# `pair join` waits forever, and a failed pairing leaves an admin node behind
> Summary: `pair join` ignores `--timeout` (`race_until(None, ..)`), so it hangs for good when no node of the account is reachable, as in notes/dogfood.md's setup (members dial only a shared node of another account, `--no-lan`, no relaying: issues/p2p-own.md). The offering node has already granted the new key admin on the account, so each attempt leaves an admin node in `node ls` that never existed.
> Priority: normal
> Tags: cli, accounts, tests

**Steps** (bf9d534d3): a shared node H (`serve --listen`); A1 `init`, daemon `--no-lan --dial H`; `pair offer` on A1 and `pair join OFFER` on a fresh A2 with `--no-lan --dial H --timeout 120s`, request and reply carried both ways. The offer exits 0; the join never returns (the reply's locator names A1 by an empty `peer://` and H, which does not hold the account). With `--dial <A1's listen address>` on the join it pairs in seconds. Afterwards `node ls` lists every attempted node as `admin`.

**Cause** (checked): cli/src/cmd.rs `Cmd::Pair(PairCmd::Join)` races `Joining::finish` with no deadline, against notes/cli.md ("other waits default to 30 s"). `Offering::accept` grants before the joiner reaches the account, which the design accepts (the offer is the trust), but nothing ends a grant whose node never came.

**Direction**: bound the join by `--timeout` and say what is left (the store is made and its redemption pending: whether `serve` on it finishes the pairing, or the store must be deleted and the grant removed, is the open part). Pairing in a setup where the account's nodes reach each other only through a node of another account waits on relaying (issues/p2p-own.md) or on that node carrying the account.

**Tests**: osis-cli `cli::pair_join_with_the_account_unreachable_ends_at_its_timeout` (ignored on this issue) pairs with the offering node never syncing: the join must exit 6 at `--timeout 1s` and the offering node list no node that never came. `cli::each_wait_on_an_unreachable_node_ends_at_its_timeout` checks the other waits (`link redeem`, `contact add`, `chat join`, a grant to the public; `sync` is `timeout_zero_plan_cli_2`'s): they end at their timeout.
