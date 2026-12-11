# A backdated re-write becomes an epoch's rotation commit
> Summary: An admin whose path is not taken in for keys on a side re-writes an honest epoch's keyset record in a commit stamped before its rotation commit; that commit becomes the rotation commit there and the epoch waits on that side, content already sealed under it included. Read from code and spec, not modelled or tested.
> Priority: normal
> Tags: keys, engine, security

spec/keys.md §1 (rotation commit of: the earliest held role commit whose own valid `keys.0` delta wrote the record), §4 Validity of key writes (a keyset write needs only admin at its `ts`), §9 Established (the path condition); `apply::keys::refresh_intro`.

## The problem
Q holds admin on a thing through a grant across sides (or any grant not taken in for keys at some nodes). After an honest rotation commit C makes epoch e, Q writes a role commit stamped between its own grant and C, putting e's keyset record (public, so copyable). It is valid, so it is the earliest own write of e's record: e's rotation commit there. Its path does not rest, so e waits on that side, and so does whatever was sealed under e before the re-write arrived; the side's next rotation does not list e, so that content stays unread there unless e is otherwise established. Q can do this to each new epoch while its grant stands; a removal of Q listing its commits ends it (a later backdated write is invalid). The earliest-record order predates the rotation-commit rule: the earlier rule picked the earliest record too.

## Direction
Untraced. Something only the epoch's rotator can produce should pick its rotation commit (the commit whose history box opens under e's secret, the wrap, or a record field committing to the secret), checked where a node can check it; or a re-write's record should never precede a write by another author it copies. Model it in `ForkIntake` (a backdating Q) before building.
