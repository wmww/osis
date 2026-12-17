# Retained copy
> Summary: Why a removed reader's copy is kept or erased by what the ending write says (spec/keys.md §13): where the default and the word live, and rare corners.

**Principle: the write that ends a role says whether the copy stays.** Only its writer reads the thing's default. Reading the default at the ending was rejected: a default changed later changed endings judged later, and nodes judging at different moments disagreed.

- **The default** is `retain` in `retention^.0` (absent: erase). That aspect is already a current setting that admins alone write and every node reads. Two admins changing it and the retention rules at once lose one of the changes.
- **An end says retain by a bit in its commit's header beside the actor it ends**: signed, and held wherever the header is, so a follower that holds grants as headers alone reads it as a holder does, and no part held back changes what is erased. The part is a plain reset. A liar gains nothing by it: whoever signs an end chooses retain anyway, and a copy keeps only what its node already opened (spec/permissions.md, No taking back). A finalize reads the grant's `retain`, so another writer cannot choose for the grant's actor.
- **A timed grant says it when written**, since an expiry has no remover; a finalize repeats it.
- **A link's thing takes the target's default when made**, so joiners that leave read it too. A later change there does not reach it.
- **Removing a node erases**, whatever the account's default. A copy held through the account goes with it.
- **A copy stays while one way to it keeps**, and is judged again with every actor lost beside it, so the order they are acted on in does not matter.
- Keeping is cheaper than erasing: nothing per body, and no shredding.

## Rare corners
- A purge after the removal usually never reaches the copy, as nothing syncs it. Only ever less is kept than said.
- A hostile source can make a copy be erased by hiding a second way that keeps it, or a renewal. It cannot make one be kept.
- A role that ran out while the node is offline drops nothing until the node has heard what is on its way, or for 90 days (issues/timed-loss-wait.md). So an app offline sees the thing go, and come back as a copy once the node has heard.
- A write from before the `until`, sent after others rotated for its end, is refused by blind stores and lost with the drop, as any late write.
- With only part of the history, a node may erase what the whole would keep, never the reverse.
