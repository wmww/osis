# Listing a thing's fields fails if one value is too large
> Summary: kit's `Data::field_rows` returns `TooLarge` for a thing with one value past the read limit, instead of a row saying so, because osis cannot even list such an aspect without reading it whole.
> Priority: normal
> Tags: app, osis, tests

Test: osis-app `fields::a_value_too_large_to_read_is_no_empty_row`, ignored on this issue.

Cause checked: `Reader::aspects` must tell whether each aspect is present, and for a state stored whole that takes all of it. The test passed earlier only because the writer's cache was not charged.

Direction: know that a state is present without holding it. What a listing shows should not depend on a value's size.
