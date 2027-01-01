# A close can leave another thing adminless unasked
> Summary: A thing whose last admin is the actor of G is left adminless when G is destroyed or expires, with no `leave_adminless`, against notes/permissions.md, The last admin.
> Priority: normal
> Tags: osis, engine, tess-call

`apply::validity::leaves_no_admin` reads grant writes only. When G ends, those behind it close its actors (spec/actors.md §9). That writes nothing on T, yet every grant such an actor holds then gives nothing.

What to choose, as either way a user sees it:
- **The check covers a destruction too**, by the held things that grant an actor of G admin. `Osis::destroy` then refuses, and needs a word that it is meant, as `leave_adminless` is for a leave. An expiry has nobody to ask, and what this node does not hold is not seen.
- **The principle says that an actor's end takes its roles with it**: whoever destroys a thing ends what its actor alone administers. Nothing to build, and the docs of `destroy` and notes/permissions.md say so. The one that holds in every case.
