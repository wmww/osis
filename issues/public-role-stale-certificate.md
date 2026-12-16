# A node keeps a thing's secrets for good on an old public grant
> Summary: The public's role counts wherever a node holds the public's grant, even as a mere certificate. A node that stops syncing such a thing never hears that the public was removed, and keeps all its secrets.
> Priority: normal
> Tags: engine, keys, retention, keys-rethink

`rotation::lost::role_here` gives the role, and the drop after a loss judges by it. Nothing more is readable, as the content is gone.

Direction: let the public count only where the thing's grants count, like any holder, and enter a public thing through its stub like any granted one (spec/sync-set.md §2 has the exception). Check that every way into a public thing brings its stub. The alternative, judging the drop without the public, makes two roles where there was one.
