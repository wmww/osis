# A delta linking a page twice: what its blob wait lacks depends on order
> Summary: `apply/walks.rs` checks each page at the place a pass first reaches it. A delta linking a page twice, which decoders refuse, is so refused or waited for at different times in different arrival orders. It never applies either way.
> Priority: low
> Tags: engine, tests

Any writer of a commit a node keeps pending can write one. A pass does not know what earlier passes reached. Direction: refuse every tree of a walk at a page linked twice, found alike in every order, without keeping state per held blob. No test builds this.
