# A damaged or missing store file is not told as one
> Summary: redb panics on a cut or damaged file, so an open or a step panics instead of failing with `Storage`; and with the root file gone, `Osis::create` writes a new store over the old file.
> Priority: normal
> Tags: store

- **Damage**: a store file cut short at 4 KiB, a quarter, a half or its last page panics in redb at the open. Of 200 copies with 512 bytes zeroed, 5 panicked, 1 read as no store, 12 failed as they should, and the rest hit nothing that was read. None read as other data. A panic under the node lock closes the node (`ReadOnly::locked`). One in an open reaches the app. notes/architecture.md §3 promises no panics on data. Direction: take a panic of redb's as a failed call in `RedbBackend::call`, or have redb check the length.
- **Root gone**: `Pager::create` asks only whether a root is stored. Over a full file it writes its own rows, and the old root put back later no longer opens it (`root epoch`). A crash inside `create` also leaves rows and no root, and there `create` must run again. Direction: refuse where the pointer row shows more than a first landing.
