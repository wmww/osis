# A stub is served purge commits it cannot use
> Summary: A stub of a thing gets all its role entries, and purge requests count as role entries, so it stores every purge commit of the thing, usually unable to open them.
> Priority: low
> Tags: sync, spec, keys-rethink

A blind store can tell a role entry only by the domain of its signature, and purge commits need that domain to be exempt from its limits. A second domain would tell them apart (spec/crypto.md §2, spec/wire.md), at the price of one more case in every stamp and deposit check. Or leave it: the cost grows with purges on the thing.
