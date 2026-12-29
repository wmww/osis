# A node put out of its account cannot make one by the CLI
> Summary: `osis init` refuses a store that is there, and nothing else makes an account, so a node that was revoked can only start a new store, though `Account::make` works on it.
> Priority: low
> Tags: cli

Checked with real daemons: after `node revoke` the node's `whoami` shows itself as `me`, `node ls` says "this node acts for no account", and `init` exits 8. `Account::make` on such a node makes it another (test `a_revoked_node_acts_for_no_account`). `pair join` wants a fresh store too.

Direction: `init` on a store whose node acts for no account makes one.
