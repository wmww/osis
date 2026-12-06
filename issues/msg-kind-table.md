# Message kinds in one table
> Summary: Adding a wire message kind takes four unrelated edits found only by failing tests (proto `msg.rs` kind/flow/codec, `msg/tests.rs` KINDS, proto `tests/it/differential.rs` layout and push list, osis-sync `session.rs` `Incoming::to`); an unrouted push kind silently closes the connection (a reconnect storm, not an error). One table of kinds should drive all four, and `Incoming::to` should fail loudly on a kind `flow` knows.
> Priority: low
> Tags: proto, sync

The same gap shows in retired kinds: 38, 45 and 46 (retired with Members and Lost) are still routed in osis-sync `Incoming::to` and named in `To::Opens`' doc (Lost, Digest, Members), and proto's `top_bit_kind` still lists 38 and 55.
