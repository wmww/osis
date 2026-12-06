# What a sync holder opens beyond role entries
> Summary: A sync holder of T opens the header of every role commit it opens, naming each thing and aspect that commit writes, so a store learns which other things a role commit of T also writes; spec/sync-store.md §2 does not list it.
> Priority: normal
> Tags: sync, crypto, spec

A face of issues/keeper-learns-past-promise.md.

Allowed (spec/sync-store.md §2 What a sync holder learns): T's roster (key grants included), admin history, creation record (mint admin, link target), commit frontiers, the evidence of T's role entries (grants on T's admins' paths, records up their chains) and the public key records of T's holders, under T's sync roles secret, each a copy of the walk's cut (spec/permissions.md §4 Copies, spec/crypto.md §5 Who wraps under what).

Beyond it: the header of every role commit it opens. notes/terms.md (Role entries) and spec/permissions.md §4 say what a holder holds, not everything it opens. Either the spec lists headers as learned, or the design hides them (issues/per-thing-headers.md).
