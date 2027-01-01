# A vouch made unasked may do what nobody wanted
> Summary: Nodes vouch by themselves for what they had in time. One can so open a fork it cannot see, or bring back what a revoker left out on purpose.
> Priority: normal
> Tags: perm, engine, spec

No test has either.
- **Two vouches cross.** A node vouches for no revoke that opens a fork it can see (spec/validity.md §1.8), but cannot see one that rests on a commit it lacks, or on another's vouch. Bob revoked Carol and Erin, and Alice revokes him unaware. Carol's node had his revoke of Erin alone, and Erin's his revoke of Carol alone. Each vouches for what takes the other out, and people are asked anew.
- **A list's silence reads as "had not heard".** Carol lets Mallory in. Erin sees it, revokes Carol and leaves that grant out so that it falls. Dave's node had it in time and vouches for it, so Mallory is in until somebody revokes her by name. No API of ours writes such a list.
