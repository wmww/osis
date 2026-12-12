# A pairing that never finishes leaves an admin node in the account
> Summary: `Offering::accept` grants the new node admin on the account before it has reached the account, so a `pair join` that ends at its timeout (no node of the account reachable) leaves a node in `node ls` that never came, holding admin by a key that may be lost with its store. Needs a design.
> Priority: normal
> Tags: accounts, cli

**Cause** (checked): `Offering::accept` (libs/account) writes the grant by the request's keys (notes/accounts.md Pairing); nothing ends a grant whose node never came. The joiner's side ends at `--timeout` (exit 6) but cannot reach the offering node to undo it.

**What does not work**: hiding such a node from `nodes()` (it holds admin: listing it is true). Granting by a link at redemption (spec/links.md) makes the node a holder through the link's thing, not a direct holder of the account.

**Direction** (open): a grant that lapses unless its node comes (`until` on the pairing grant, cleared by the new node once it reaches the account: an arbitrary window, notes/arbitrary-values.md), or the offering user told and asked to `node rm`. Also open: whether `serve` on the left store finishes the pairing (its strong to the account and settings are written; the locator's dial hints are used only while redeeming).

**Test**: osis-cli `cli::a_pairing_never_finished_lists_no_node` (ignored on this issue). Setup where pairing cannot work at all: issues/p2p-own.md.

Decision (coordinator): not a Tess call. The offering node writes no grant for a node that has not arrived: the grant is written when the new node proves itself on the pairing connection; an offer never taken leaves nothing.

**Blocked** (building the decision): there is no pairing connection before the grant. Checked (osis-account `pair` with the grant moved to after a wait for a connection proving the new node's thing, a probe of the offering node's connections): no connection between the two nodes ever forms, either side. The reply's locator names the offering node by its dialable key with no URL (`Osis::link_peers`: its configured `dial` addresses only), and redeem dials only hints with a URL; guessed: today the offering node dials the new node once the grant makes it a holder. So the design needs how the two nodes meet before any grant, e.g. the offer or reply carrying an address the new node dials (then `pair join` proves its node thing there and the offering node grants), or the offering node dialing an address the request carries. Either is a new wire or text field (spec/wire.md §10) and an API call to wait for a connected node.

