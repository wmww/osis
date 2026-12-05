# Derivation could be one hop
> Summary: Since every mint admin is an actor (random epochs), a derived epoch's epoch of M is random but in a fork made while M became an actor; deriving only from random epochs of M would make every derivation one hop, so the multi-hop derivation list (spec/wire.md §4 Section, `MAX_CHAIN_DEPTH` for salt rotations), the composing clause (spec/crypto.md §4 Derived epochs) and the chain walks in code (`Core::epochs`, `held_path_secret`, `section_chain`) could go.
> Priority: low
> Tags: engine, keys, wire, spec

- Why still multi-hop today: a derived epoch of M can stay current at a node only where M's making rotation forked with a derived rotation of M, or from before M was made an actor (superseded by the making rotation). Both are rare edges, and nothing needs D to derive from them.
- The change: spec/crypto.md §4 Derived epochs reads "s M's secret of r at a random epoch of M"; the Section's derivation list becomes at most one salt (the mint admin is the record's); the composing sentence and the salt-rotation depth rule go. Code: `ActorEpochs::add_derived` takes random base epochs only; the record-chain loops in `Core::epochs`, `write::held_path_secret` and `per_unit::blobs::section_chain` become one step.
- Not done with mint admins as actors to keep that change landable; a wire change.
