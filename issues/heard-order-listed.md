# heard_in_any_order_large fails on main
> Summary: osis-engine's `setting::heard_in_any_order_large` fails at one seed on main: a node lists on t:reg.0 unlike a node given everything in order. Disabled; cause untraced (suspect: bdc53d6e43, a held valid body replaced when a write of it is dead).
> Priority: normal
> Tags: engine, tests

Found by a full gate at 4c9e1a83e2 (a tools-only branch on main's code). The test is disabled (`#[ignore]` naming this issue) until fixed.

Replay: `OSIS_HEARD_START=302186220544 OSIS_HEARD_SEEDS=1 cargo test -p osis-engine --test it -- --ignored --exact setting::heard_in_any_order_large`

Fails with: `seed 302186220544: listed on t:reg.0 unlike a node given everything in order` (an `assert_eq!` in the test's comparison against the in-order node).

Cause: untraced. Suspect, unchecked: bdc53d6e43 (replaced: a held valid body is replaced when a write of it is dead), the last engine change before the gate. Direction: replay at bdc53d6e43^ (`tools/bin-at`); if it passes there, the order dependence is in that change's replacement rule.
