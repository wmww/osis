# A close can leave another thing adminless unasked
> Summary: Un-making or destroying a thing G that is the last admin of T leaves T adminless with no `leave_adminless`, against notes/permissions.md, The last admin.
> Priority: normal
> Tags: osis, engine

`apply::validity::leaves_no_admin` reads grant writes only. A close of G (spec/permissions.md §1.5 Close) writes none on T, yet every grant G holds then gives nothing.

Direction: the check also covers a closing part, which needs the things G has roles on, from its held grants; or the principle says that a close takes its thing's roles with it.
