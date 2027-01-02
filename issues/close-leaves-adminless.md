# Destroying a thing can leave others without an admin, unasked
> Summary: If the actor of G is the only admin of T, and G is destroyed or expires, nobody can ever change T's grants again. Leaving or revoking asks first (`leave_adminless`), this does not.
> Priority: normal
> Tags: osis, engine, tess-call

An actor ends with its thing (spec/actors.md §9). On T nothing is written and nothing is seen: its grant to the actor still stands, and gives nothing. `leaves_no_admin` (osis-engine, apply/validity.rs) reads grant writes alone. notes/permissions.md says that a thing goes adminless only by a call that says so.

**For Tess**, one of:
- **Say it**: whoever destroys a thing ends what its actor alone administers. Nothing to build but the docs of `destroy` and the principle in notes/permissions.md. It is true in every case, an expiry and things this node does not hold among them. I would take this one: what an actor's end means for T is no matter of G's.
- **Ask**: `destroy` refuses while a thing held here has G's actor as its only admin, unless told that it is meant. It helps where that can be seen, which is not always, and never at an expiry.
