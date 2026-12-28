# A close can leave another thing adminless unasked
> Summary: A thing whose last admin is the actor of G is left adminless when G is destroyed or expires, with no `leave_adminless`, against notes/permissions.md, The last admin.
> Priority: normal
> Tags: osis, engine

`apply::validity::leaves_no_admin` reads grant writes only. When G ends, those behind it close its actors (spec/actors.md §9). That writes nothing on T, yet every grant such an actor holds then gives nothing.

Direction: the check also covers a closing and a destruction, by the held things that grant the actor; or the principle says that an actor's end takes its roles with it.
