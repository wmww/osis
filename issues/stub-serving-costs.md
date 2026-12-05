# Serving holder stubs: the stub covering search costs a whole account per change
> Summary: `Engine::stub_covering` (an open covering, for a thing unit in the stub class, each holder at sync or above on what it covers, spec/sync-opens.md §4 Covers) searches every thing its thing reaches at each change there; a node thing reaches its whole account. Unmeasured.
> Priority: normal
> Tags: sync, engine

- `sync: stub covering` counts per change; at an idle reconnect it grows with the things held (idle.rs `probe_counts`: 16 at n, 25 at 10n for a reader, beside `sync: covering` 17 and 35), within what idle's test allows. Not yet counted at large n.
- An idle reconnect of a store and a reader that are not the writer (nodes 1 and 2 of idle.rs's world) sends 4093 bytes at n and 7566 at 10n (`opens: opens judged` 4 and 13, `opens: log entries named` 9 and 16): unchecked whether stub units named per listing cause it; idle's test does not reconnect that pair.
