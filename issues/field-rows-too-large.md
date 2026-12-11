# field_rows fails whole on a value too large to read
> Summary: `Data::field_rows` of a thing with one aspect past the read limit returns `TooLarge` instead of a read-only row saying the value is larger. Untraced; fails on main.
> Priority: normal
> Tags: app, tests

Disabled: osis-app `fields::a_value_too_large_to_read_is_no_empty_row` (app/tests/it/fields.rs:121, `called Result::unwrap() on an Err value: TooLarge { limit: 1000 }`). Replay: `cargo test -p osis-app --test it -- --ignored --exact fields::a_value_too_large_to_read_is_no_empty_row`. Seen by the merge gate at 0e456de095 on a change touching no app or read code.
