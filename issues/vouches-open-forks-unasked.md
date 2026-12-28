# An honest node's vouch can open a fork
> Summary: A node vouches for no revoke that opens a fork it can see (spec/validity.md §1.8). It cannot see one that rests on a commit it lacks, or on another's vouch, and then people are asked anew.
> Priority: normal
> Tags: perm, engine

**Two vouches cross.** Bob revoked Carol and Erin, and Alice revokes him unaware. Carol's node had his revoke of Erin alone, and Erin's his revoke of Carol alone. Each vouches for what takes the other out. No test has it.
