# A removal's evidence first logged after a later rotation that also cut the holder out
> Summary: certificate copies and record blobs are wrapped under the roles secret of the epoch the newest one supersedes (spec/crypto.md §5 Who wraps under what), so a holder removed at the last rotation opens its removal's evidence; where that evidence is first logged under the sync ID only after a later rotation that also cut the holder out, it opens none of it and never takes its removal.
> Priority: low
> Tags: security, sync, engine

Found by sheave-p14-stubrm (515ef3d3ac), untested. The exact rule (wrap each blob under the oldest epoch any holder needing it holds) costs a walk of every rotation's evidence per blob sealed; recorded as rejected in notes/sync-access.md. A cheaper shape is open: the evidence travels with the removal's own commit, which is already wrapped under the superseded epoch.
