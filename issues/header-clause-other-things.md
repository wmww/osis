# The header clause counts an opening on another thing
> Summary: spec/keys.md §17's header clause lets a node wrap a commit's blob under its chosen epoch of thing T1 once some read epoch it unwrapped an entry under, or opened a genuine section under, is established at it, whatever thing that epoch is of. An opening on T2 says the header reached T2's holders, not T1's: a node lacking T1's removal of M re-wraps a lasting header of a commit written on T1 and T2 under a T1 epoch M holds. Cause read, not run.
> Priority: normal
> Tags: security, keys, engine

Found reviewing d6f3dfc3e6 (the section half of the clause); the wrap half had the same shape before it.

## Shape
- R removes M from T1 (rotation W, epoch e_R1 without M) and writes commit c with parts on T1 (under e_R1) and T2 (under e_T2; M holds no role on T2). R's blobs: T1's unit wrapped under e_R1, T2's under e_T2. Each carries the whole header (spec/wire.md §4), so the header reaches holders of e_R1 and e_T2, not M.
- V holds e_R1's secret but not W, so e_R1 is not established at V and V's chosen epoch of T1 is one M holds. V unwraps both blobs.
- V holds no content of c's T1 part (dropped, or a lasting header-only blob: spec/sync-judgement.md §1). The departures clause then binds nothing on T1, and the header clause passes by e_T2 (`per_unit::opened::header_pass`: `unwrapped_gone` is one flag per commit; `established_genuine` per part, any thing). V wraps the T1 header-only blob under its T1 epoch: M reads c's header (T1's aspect keys and delta hashes, written after M's removal).

## Direction
Judge the header per wrap: a wrap under an epoch of T passes the header only by an opening (an entry's wrap, or a genuine section of a part) under an established epoch of T, or of a thing whose read secrets are T's (the departures clause's own reading of a wrap's thing). Model first (ForkPass.tla has one thing; Reseal.tla models no header). issues/per-thing-headers.md would remove the shape: a T1 blob would carry T1's entry alone.
