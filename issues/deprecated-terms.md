# Names the code still has to change
> Summary: Names left by the pass that brought vision's words to the code: inner author, `Written`, `Kind`, and tests that cast Alice, Bob and Carol; and comments that name sections of spec/actors.md by old numbers.
> Priority: low
> Tags: naming

The words: notes/terms.md; the old ones, refused in code and texts alike: tools/old-words.toml. `tools/policy.py` refuses none of these: change each where its code is worked on anyway.

- **Inner author** (spec/actors.md §6, `InnerAuthor`): vision's **actor path**. The concept is being redesigned, and keeps its word until then.
- `Written` (osis-engine): what the API has, a write returns the fields of `Stamp`.
- `Kind` (osis-commit), the header's: a name that is not the API's `CommitKind`.
- Alice, Bob and Carol as a cast in tests, mostly osis-sync `holding.rs`, `grants.rs`, osis `sharing.rs`, `watch.rs`, and the roles-model: role letters (H, W, R).
- **Old section numbers of spec/actors.md** in comments:
  - §5.4 where words written unasked are meant, now §5.5: osis-perm `vouch.rs` (three), `tests/it/net.rs`, `hand.rs` (`what_came_after_the_date_is_not_said_to_be_had_in_time`, `one_who_had_the_succession_says_so_to_who_revokes`); osis-engine `flows/vouches.rs`, `flows/grants.rs`, `tests/it/counts.rs`, `words.rs` (two).
  - §5.3 where hidden role commits are meant, now §5.4: osis-engine `sides.rs` (two), `tests/it/attack.rs` (`a_made_up_leave_keeps_nobody_from_reading`); osis-perm `hand.rs` (`a_hidden_grant_matters_until_an_admin_has_spoken`).
  - §3.3, 1, now §3.2, 1: osis-perm `hand.rs` (two).
