# field_rows fails whole on a value too large to read
> Summary: `Data::field_rows` of a thing with one aspect past the read limit returns `TooLarge` instead of a read-only row saying the value is larger: `Reader::aspects` itself fails, since telling a whole-stored state's presence holds all of it. The test passed only by a cache until ad6fc299c2.
> Priority: normal
> Tags: app, osis, tests

Disabled: osis-app `fields::a_value_too_large_to_read_is_no_empty_row` (app/tests/it/fields.rs, `called Result::unwrap() on an Err value: TooLarge { limit: 1000 }`). Replay: `cargo test -p osis-app --test it -- --ignored --exact fields::a_value_too_large_to_read_is_no_empty_row`.

Cause: `field_rows` lists aspects by `Reader::aspects` (`View::aspects_within` under the read limit) before reading any, and handles `TooLarge` only on the value's own read. A 2000-byte string stored whole costs its whole length to tell it present, past the limit of 1000, so the listing fails. Before ad6fc299c2 (Engine views: reads on a committed View; bisected: the app first builds again at the next commit, 1712ead70c, which fails) `Tx::load_lazy` charged no bound for a state already in the writer's cache, and the test reads right after its own commit: the same data read cold failed the same way. The view charges every read alike, as it should.

Direction: either a state's presence is known without holding the state (so `aspects` lists a large aspect within any limit, and only its value read fails), or `field_rows` cannot list a thing holding one and the test's promise goes. The first fits the read bound's purpose (spec/wire.md §12): what a listing shows should not depend on a value's size.
