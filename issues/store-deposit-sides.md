# A store lets every side delete a deposit
> Summary: A node keeping S unread under a fight treats an unstamped entry as taken by every side, so a party removed on one side deletes deposits made under the other side's own sync epoch; a deposit's signature names its epoch, so the side rule can judge it.
> Priority: normal
> Tags: sync, security

`Head::side_deletes` takes a Delete of an unstamped entry under any side's head write key (spec/sync-store.md §6 Delete: "an unstamped entry every side takes"). That breaks the store's rule that a party deletes what its side takes, never what only the other side takes (notes/forks-principle.md, The store): b, removed on a's side, deletes every deposit made to a's side after a's rotation, for as long as the fight stands.

A deposit is signed under the deposit key of a sync epoch (spec/sync-deposits.md), so it is of the sides that take that epoch in, as a stamp is of the sides that take its write epoch in. Fix: `HeadSide` carries the deposit keys of the epochs another side takes in and it does not (as `foreign` does write keys), the store keeps the deposit signature's verdict as it keeps a stamp's, and a Delete of a deposit is taken where one side has the signing key at its head and takes the deposit's epoch.

Design: notes/store-sides-design.md (3 Every entry is of what admitted it; build piece 2). The fix above is right and needs nothing on the wire. The same rule covers a role entry taken on its own signature: it is taken by the sides its commit gives on.
