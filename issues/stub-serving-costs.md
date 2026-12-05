# Serving holder stubs: the stub covering walks the shared things it reaches per change
> Summary: `Core::stub_covering_now` (spec/sync-opens.md §4 Covers, a thing unit in the stub class) walks every thing that is no leaf its thing reaches (`Held::reach_branching`) whenever one of them moves: for a node thing, its account's shared things, per change there. Leaves (things minted and shared with nobody) cost nothing.
> Priority: low
> Tags: sync, engine

- Counted: engine `scale::a_node_things_stub_covering_is_flat_in_unshared_things_*` (3 things judged at 10 and 100 unshared things). Not counted against many shared things.
- What a fix needs: the sharing points on which a thing holds sync or above, kept per thing and moved only where a grant on the way moves; a recursive memo cannot do it (grants form cycles: a cutoff's row read while that cutoff judges panics).
