# A close can leave another thing adminless unasked
> Summary: Un-making or destroying a thing G that is the last untimed admin of T leaves T adminless with no `leave_adminless`, against notes/permissions.md's principle that a thing goes adminless only by a call that says so.
> Priority: normal
> Tags: osis, engine

The last-admin check (notes/api.md, The last admin; `apply::validity::leaves_no_admin`) reads grant writes only. A close of G (spec/permissions.md §1.5 Close: `actor.0` false, or a destruction request) writes no grant on T, yet from it on every grant G holds gives nothing, so T, whose only untimed admin was G, has none. Nobody is asked.

Direction: either the check also covers a closing part (the things G is the last untimed admin of, from G's held grants), refused unless the call says it is meant; or the principle is restated to say a close takes its thing's roles with it, as an `until` passing does. The first needs the grants a thing holds, by the thing that has them.
