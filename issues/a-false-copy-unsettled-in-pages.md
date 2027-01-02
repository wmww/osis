# What a false copy beat comes back as a page is loaded
> Summary: Where a false copy puts one entry's dot under two keys, a text inside it that lies in pages of its own is held otherwise after it was loaded than after it was joined: a position that the other record's moves beat is there again. Two checks of debug builds stop on it; what it can change in a read is the order of chars.
> Priority: normal
> Tags: crdt, engine, security

**How**: the records of one dot are settled together (`state::settle_dot`): a write sits in one of them, and an element's two latest positions count over all. So a char's creation in one record can lose its place to two moves in another. No encoding says so, as a creation always goes with its place (spec/crdt.md §3.3 Pruned); who decodes the whole prunes it again (`stream::Whole::done`). A page is put in as it was stored (`Fragment::put_page`), and a page of the text knows nothing of the other record.

- Then the state in memory is not the one the join had: "joined: state not pruned" (`ops::joined`), and past that "a page changed and was not written" (`pages::check_written`).
- Replay: `OSIS_PAGED_START=70654 OSIS_PAGED_SEEDS=1`, `what_is_undone_reads_as_before_large`. The reads there are the same either way. By reading the code, an element without a place stands at the end (spec/crdt.md §6.2) and one with its creation's does not, so nodes may show one text in two orders (not seen). Only a hostile writer makes it, and nothing of a value goes.
- That property ends a story where a check stops on it, if an entry's dot has two keys and one record holds moves that beat a creation in another.

**Why no mend at the place**: settling as a page is loaded is what put-in pages ended: it moves what another page holds (notes/engine-paged-design.md, The rule). Loading all of such an entry's pages together is an exception for lies alone. A mark in the stored page that a place is beaten would be one more thing a page says of another.

**Direction**: an entry has one record: issues/what-a-map-entry-is.md. Then nothing is settled between records.
