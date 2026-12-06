# NetStream still models the digest and Lost
> Summary: core/test/tla/net/NetStream.tla's `SReconcile`, `DeclineLost` and `LostRetest` flags (and their many configs) model the digest agreement and Lost that spec/sync-opens.md no longer has; NetMember models what replaced them. Rework the flags to statements and ended service, or drop them with their configs.
> Priority: low
> Tags: tests, sync

Left on the `opens-build` branch for time (notes/opens-design.md, piece 5 of its build). NetStream's stream rules themselves (joins, reports, sends counted) are unchanged by the redesign.
