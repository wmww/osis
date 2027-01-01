# A node put out of its account has no way to another
> Summary: A node revoked from its account (or lowered below write) acts for none. The app then refuses to start on that store, and a revoke arriving while it runs fails every render that reads home. The CLI says so and offers nothing, though `Account::make` works on such a node.
> Priority: normal
> Tags: app, kit, cli

- **App**: `Account::of` gives none, so kit's `home()` fails `Invalid`. `kit::store::open` makes an account only for a new store; `render/start.rs` reports a failure otherwise. Nothing watches for the account going away. Decide what the user sees: a new account as a fresh store makes, or a "revoked" screen offering that.
- **CLI** (checked with real daemons): `osis init` refuses a store that is there, and `pair join` wants a fresh one. Direction: `init` on a store whose node acts for no account makes one, as `a_revoked_node_acts_for_no_account` (libs/account) does.
