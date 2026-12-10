# What a node holding many things still pays per write
> Summary: Minting one thing still does some work in proportion to what the node holds: the certificates follow merges and diffs the account's whole certificate (set operations, no derivation), debug whole checks, and covered body drops and forgetting (not yet traced). Most of a make's cost at 2,000 things is the certificates follow (`follow_certificates`, `close_records`, `Evidence::closure_of`, and the memo comparisons of its per-thing answers), so a 2,000-thing test runs by hand.
> Priority: normal
> Tags: engine, sync, performance, tests

A face of issues/work-grows-past-change.md.

Counted: osis `minting::minting_a_thing_with_admin_home_costs_what_it_changed` (role lookups, timeline components moved, chain reach, the certificates follow's record contributions and reads, status's own commits taken; the least of three makes, so a cost spread over many makes, such as compaction, is not in it). What one thing stores and sends: notes/thing-cost.md. Measure with `tools/icount` and `tools/cpuprof` (per make: a run with 100 more makes less one without).
- **Certificates follow, merge and diff** (`Engine::sync_certificates`, `close_records`, `Certified::put`): each record's contribution is a memo (`Core::record_certs`), so a make derives one record's; but the follow still builds the account's certificate whole (its `ev.edges` loop, one memo hit and merge per record) and `put` diffs it against the last: O(certificate) set operations per make. Lever: a certificate as a counted union of per-source contributions with change feeds from the derivation (`ev.edges`, `required`) and the unit, rows written from the union's differences; a source going recloses that read thing from its memos (cycles in record contributions).
- **Debug whole checks** (`check_states`, `check_rebuilt`): O(state) per transaction by design.
- **Body drops and forgetting** (`shred_covered`, `forget_commits`): each streams its body and rewrites the pages it reaches; not yet traced to what grows.
- **Per thing of a big commit** (osis `commits::changes_on_as_many_things`): `write::framing_for` and `follow_certificates`.

Flat: paged state (a make writes one page; `scale::a_set_grown_one_element_a_write_writes_what_it_gained`); compaction weighing per make, amortized (a snapshot's encode is O(state) at a rate falling as 1/held). Every snapshot of the account's `holds.0` is preceded by one weighing that declines (the trigger compares with a stale snapshot cost): a constant factor. Rejected: keeping a session's decoded pages across transactions (saves none of the growth, needs a cache equal to the store under rollback).

## Minting by batch: a test run by hand
Minting 2,000 things takes minutes in a debug build (each thing has its own dial peers, stranded judgement, role duty, credentials and certificate follow), so osis `commits::changes_on_as_many_things` runs by hand (its 200 vs 2,000 linearity check passes). Its per-thing counts jump by size (`path wait: write read`, `status: stranded`, `dial peers`, `life: role duty owed`, certificate follows). Guessed: home's `holds.0` compaction (a snapshot at b derives each listed thing at once) triggers in a different minting commit by size. The check needs sizes whose minting takes one path, or a check per thing of each kind. The commit itself is linear at any size: `commits::one_commit_on_n_things_costs_linear_work`.

## Disabled test
osis-kit `layout::a_scroll_costs_the_same_at_any_length` mints 1,100 things in its setup, past the gate's hang limit under load; it is disabled (`#[ignore]`) until minting stops growing with what the node holds. Replay: `cargo test -p osis-kit --test it -- --ignored --exact layout::a_scroll_costs_the_same_at_any_length`.
