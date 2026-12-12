# `pair join` waits forever, and a failed pairing leaves an admin node behind
> Summary: `pair join` ignores `--timeout` (`race_until(None, ..)`), so it hangs for good when no node of the account is reachable, as in notes/dogfood.md's setup (members dial only a shared node of another account, `--no-lan`, no relaying: issues/p2p-own.md). The offering node has already granted the new key admin on the account, so each attempt leaves an admin node in `node ls` that never existed.
> Priority: normal
> Tags: cli, accounts, tests

**Steps** (bf9d534d3): a shared node H (`serve --listen`); A1 `init`, daemon `--no-lan --dial H`; `pair offer` on A1 and `pair join OFFER` on a fresh A2 with `--no-lan --dial H --timeout 120s`, request and reply carried both ways. The offer exits 0; the join never returns (the reply's locator names A1 by an empty `peer://` and H, which does not hold the account). With `--dial <A1's listen address>` on the join it pairs in seconds. Afterwards `node ls` lists every attempted node as `admin`.

**Cause** (checked): cli/src/cmd.rs `Cmd::Pair(PairCmd::Join)` races `Joining::finish` with no deadline, against notes/cli.md ("other waits default to 30 s"). `Offering::accept` grants before the joiner reaches the account, which the design accepts (the offer is the trust), but nothing ends a grant whose node never came.

**Direction**: bound the join by `--timeout` and say what is left (the store is made and its redemption pending: whether `serve` on it finishes the pairing, or the store must be deleted and the grant removed, is the open part). Pairing in a setup where the account's nodes reach each other only through a node of another account waits on relaying (issues/p2p-own.md) or on that node carrying the account.

**Why no test caught it**: pairing is tested where the joiner always reaches the pairer (`osis-account` `pairing_and_removing_a_node` with `ManualNet`; the CLI's `pair_through` answers the offer in-process). No test pairs with the pairer unreachable, and no CLI test checks that every waiting command honours `--timeout`. Equally untested by that gap: every other user flow's behaviour when the peer it needs is unreachable (a link whose sharer and configured nodes are all gone, a contact link to a node that is off), and what a half-finished pairing leaves in the store.
