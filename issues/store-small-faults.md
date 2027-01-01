# Small faults of the store at its edges
> Summary: Two faults found by reading osis-store: a new store's folder is not made durable in its parent, and a failed read closes the store while a view it was made at still lives.
> Priority: low
> Tags: store, osis

Neither is replayed.
- **A new folder can be lost whole.** `osis::handle::disk` makes the store's folder, and `FileRoot` syncs what is in it, but nobody syncs the folder's parent. Where a file system does not write that with it, a power cut after `Osis::create` returned leaves no store. Direction: sync the parent of each folder made.
- **A failed read under a live view.** redb refuses every call after a failed read, so `RedbBackend` opens its file again at the next call. A view still open holds the old database and its file lock, so that open fails `InUse`, and where it is a commit, the store closes. Today views last one read. Once reads run beside the writer (issues/ui-thread-waits-on-node.md) they will not. Direction: a failed database's views fail for good and let go of it.
