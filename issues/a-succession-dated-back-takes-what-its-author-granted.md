# A succession dated back takes from others what its author once granted
> Summary: Whoever holds an actor's admin key replaces it by a whole succession dated before a thing T: nothing that actor did on T was then in time, so all it granted there falls, though it is revoked from T or has left. No rule can close it and also have every honest succession refuse all that a revoked one made up: a node sees the same in both.
> Priority: critical
> Tags: security, perm

Stories (`attack.rs`, `a_revoked_founder_replaces_its_own_keys_and_takes_nobody_along`, `a_revoked_admin_…`): Mallory mints T, or is let in as admin, lets others in, and is revoked or leaves. She then replaces her own actor's keys, dated before T. Everybody she let in loses T, and may speak no word. Her leave falls too, so she is back in.

Closed already, for lower successions under a whole one: spec/actors.md §2, Takes in.

## What cannot be had
Node O holds, all by keys that were current when it came: actor F lets in X as admin; X revokes F. Then comes a succession S of F, dated before both.
- **F is Mallory's own**, X is Bob, whom she let in, and S is her revenge. O is to keep both, or Bob loses T.
- **F is an account**, from which Zed was just revoked, and S is the honest succession. O had not heard of it, and Zed has shown it, as F, a grant to a friend X and X's revoke of F. O is to drop both, or Zed's friend has T.

O holds the same commits, received in the same order, in both. An actor shows nothing of what is behind it, so nothing tells them apart. The same with a leave of F in place of the revoke. How long before its receipt S is dated is no sign either: a node may have been away.

So one of the two is given up:
- **Going by the date** (spec/actors.md §4.2, as built) protects from Zed. Whoever was ever admin may at any later time take all it gave.
- **Going by receipt where F is out** protects from Mallory. Zed gains only at nodes he reaches before S does, and there it can be shown as a fork, which a user ends by choosing S. A node must then say no word unasked for what it had by receipt alone, or his friend is let in everywhere.

The second loses less: its harm ends with the time S takes to arrive, and is shown.

## A rule tried: the date as a taking
What S hides on T by its date is a taking by F on T, resting on F's grant there, at S's `ts`; any standing revoke or leave of F strikes it, and where it falls, in time is by receipt alone. In the model (a prototype, not kept) it closes both stories above for a node that had read T, and lets Zed's friend in as said. It also has a hole of its own:
- Zed shows O a grant to his friend, as F. S comes and hides it, rightly. Later F leaves T, for reasons of its own, or is revoked and O vouches for what it had. That strikes the taking, and the friend is admin at O, with no fork.

The leave or revoke that came **before** S must strike it and one that came **after** must not. No date says which, so that takes a second clause, that reads what the node held when S came. Neither modelled nor built.

The random hostile runs of `core/perm/tests/it/honest.rs` find none of this: there the authors stay, and speak for what is theirs.
