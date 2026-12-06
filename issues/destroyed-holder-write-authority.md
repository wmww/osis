# Roles through a destroyed or un-made holder still count for validity and the roster
> Summary: Destroying a thing G, or un-making an actor X (its `actor.0` false), ends its roles for keys only: validity and the roster still count its grants, so a member of X writes A under A's old epochs (write without read), and writing `actor.0` true again brings every old grant of X back. Its end must end its roles everywhere, and un-making must be final.
> Priority: normal
> Tags: perm, engine, spec

Cause checked against the spec (not run): spec/commits.md §5 ("authority that passed through it stands as its held grant writes say"), spec/permissions.md §3 Who rotates ("Validity counts every grant"), spec/crypto.md §3 Actors (un-making "ends its roles for keys"). Finding 5 of notes/adversarial-review-1.md. Tess: un-making ends roles as a destroyed holder's.

Fix, one rule for a holder's **end** (its destruction, or its un-making):
- Validity: a write along a path through G stamped after G's end (an expiry's `wall_ms`, a purge request's or the un-making's `ts`) is invalid, as one stamped after a removal; earlier writes stand.
- Roster: the role timeline shows no role of G from its end (spec/permissions.md §5.1).
- Un-making is final: `actor.0` false wins over every write of it, so no grant comes back (spec/data-model.md §9, spec/crypto.md §3 Actors). To act again, make a new thing.
- Keys: unchanged (each thing G held a role on rotates when next due).
- Check: a destruction that later falls (the cut goes with it, as at a removal that falls); backdating (the end's `ts` is its author's word, and a member of G can backdate its writes before it: a removal answers this with its frontier; the end needs the same); the end travelling with every unit of what G held a role on (its key commits carry `actor.0`, spec/permissions.md §4 Public key record). A thing minted with an ended mint admin then behaves as one held only through it: readers keep their keys, nobody rotates it, no write through the ended thing counts.
