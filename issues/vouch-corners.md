# Vouches that bring back a revoke, or a grant
> Summary: A vouch says only that its writer had a commit in time. So it can bring back a revoke that had fallen, or a grant that a revoker left out on purpose, and with that open a fork or settle one wrongly.
> Priority: normal
> Tags: perm, engine, security

Found by reading and by the model; no test has any of them. The rebuild keeps the rule (issues/design-pass.md, Deferred).

- **Two vouches cross.** A node vouches for no revoke that opens a fork it can see (spec/validity.md §1.8), but cannot see one that rests on what it lacks. Bob revoked Carol and Erin, and Alice revokes Bob, unaware. Carol's node had only Bob's revoke of Erin, and Erin's only that of Carol. Each vouches for what takes the other out, and people are asked about a fork that nobody wanted.
- **A list's silence reads as "had not heard".** Carol lets Mallory in. Erin sees it, revokes Carol, and leaves that grant out of the list so that it falls. Dave's node had the grant in time and vouches for it. Mallory is in until somebody revokes Mallory by name. Our API writes no such list.
- **A vouch dated back.** Carol revokes Dave, and only readers hear of it. Bob revokes Carol, unaware, so Dave is in again, and revokes Alice. Alice dates back a vouch for Carol's revoke of Dave. A reader who had trusted that revoke, and was away since, takes Alice's side and is not asked; the fork is only listed.
  - It takes a revoke of whoever removed Alice, made and shown to readers alone before, and fallen: so two who plan ahead while both are admins, or one with a second identity.
  - No rule tells it from the honest story, in which Alice had Carol's revoke in time and Dave had not heard of the vouch. **Direction**: tell the user of such a fork, not only list it.
