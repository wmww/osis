# Serving holder stubs: a store misses a writer's kept unit, and costs grow
> Summary: Since an open covers, for a thing unit in the stub class, each holder at sync or above on what it covers (spec/sync-opens.md §4 Covers), a writer and a store keeping its thing unread never share the kept unit (growth test), and on the base before the purge build three cost tests grew with the units shared. Causes untraced.
> Priority: normal
> Tags: sync

Holder stubs (the account's and node things, spec/sync-set.md §2) used to have no source; now they do, and nodes share many stub thing units they did not before.

- `growth::a_write_valid_again_before_its_author_hears_comes_from_a_store_*` (growth.rs:356, "node 3 holds the write"; passes on main without the change). Checked: before the partition node 3 (keeping T unread) shares T's kept unit with node 0 only, and node 1 (writer, reading T) never holds it, though nodes 1 and 3 are connected and share many thing units (several in the stub class). So node 3 never named T's kept unit to node 1 within an open of T, or no open of T stands between them (spec/sync-set.md §2 Kept units at readers). Untraced which.
- Seen on the base before the purge build (now masked: main fails these by a storm or by other causes, tools/known_failures.txt): `idle::an_idle_reconnect_*` bytes 16642 at n, 109808 at 10n (at 10n nodes 1 and 2 exchange 120 Pull/PullReply during the reconnect of nodes 0 and 2: node 1, keeping each thing unread, is a stub source of node 2's read thing units; why it syncs those thing units in the stub class is unchecked); `read::a_start_after_a_session_*` one store commit at a quiet start at 10n; `first::what_a_reader_fetches_*` more fetched and dropped at 5n (guessed: stub role entries the node cannot open).
- A cost to weigh: `Engine::stub_covering` searches every thing its thing reaches (a node thing reaches its whole account) at each change there.
