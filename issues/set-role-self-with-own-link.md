# `set_role` revoking oneself from a thing with one's own link fails midway
> Summary: `set_role(t, me, None)` on a thing `me` administers and made a link to revokes `me`'s own grant, then fails `Permission` on the second way it holds a role, through the link's thing, leaving the call half done.
> Priority: normal
> Tags: osis

Seen in the CLI (`osis create --admin me ...; osis link make T write; osis set-role T me none --leave-adminless`: exit 4). `change_role` (core/osis/src/share.rs) takes `me`'s way through the link's thing K for a join, but `me` is K's admin; `leave` handles the case by leaving K. Either do what `leave` does, or refuse before writing and point at it. Revoking oneself so also leaves K adminless, which `leave` refuses unless meant.
