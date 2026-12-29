# What a succession tells is kept twice, and in memory while it waits
> Summary: A node holds what a succession tells in the engine's row and again in its record blob, up to 4 MiB each; and a record that waits for what judges it is held whole in memory, with no bound on how many a peer sends.
> Priority: normal
> Tags: security, engine

- **Twice**: the engine's `tb/` row (`actors::told`) and the bytes of the entry's blob in the store. It lasts while the set is current. An open record blob is a function of the record alone (`BlobKey::of_record`), so `Engine::regenerate` could make it again as it does a commit's, with `made` and `unmade` told to the store as the row and the blob's name come and go (`per_unit/bodies.rs`, `put_row`).
- **In memory**: `apply::waits::Loose` keeps the whole record until it can be judged. What tells of a succession nobody has is made up for nothing, by anyone who serves the key unit, 4 MiB each; a succession with very many names is as large. Read from the code, not measured.
  - Direction: keep of a loose record its ID, what it waits for and its blob's key, and read the bytes from the store once it is due. Sync keeps the blob as its carrier, but writes it after `open_entry` returns, so a record that comes to be due within the same step has no bytes to read yet. That order has to be settled first.
