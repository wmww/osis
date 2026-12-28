# What a revoke leaves out on purpose comes back
> Summary: A list's silence reads as "had not heard", so another node that had the act vouches for it unasked, also where the revoker meant it to go.
> Priority: low
> Tags: perm, spec

Carol lets Mallory in. Erin sees it, revokes Carol and leaves that grant out so that it falls. Dave's node had it in time and vouches for it. Mallory is in on Dave's word until somebody revokes her. No API of ours writes such a list.

Direction: undo by name, a revoke of Mallory. A list that could say "had it, and it goes" would be a second kind of entry. Test: osis-perm `repro_what_a_revoke_leaves_out_on_purpose_falls`.
