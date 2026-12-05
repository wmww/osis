# A member closed while away lists its open again
> Summary: A unit leaving the sync set while no connection holds a record closes its member there and makes the open's units' digest differ, so the next reconnect lists the whole open (O(smaller set)), not O(changes); a node releasing things between meetings pays a listing per open touched.
> Priority: normal
> Tags: sync

spec/sync-opens.md §3 (Agreement) compares digests before anything else, and §6 drops a member closed while no connection holds its record, so the two records differ and §4 lists that open again (stated in §4 Cost). The held-set log could carry the close instead: the closing side names the unit gone past its found position, and the digests are compared after both sides' changes are answered (or the digest left out of the record's members closed while away). Guessed, not modelled: the order of Digest and the changes is what decides it.
