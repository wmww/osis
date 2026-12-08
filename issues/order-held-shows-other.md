# A held set shows other than the node keeping every body
> Summary: `order::held_set_decides_plain` fails at seeds 69027307855 (Addenda: a node holding a subset reads a `t:map.0` value as absent), 69027307861 (PartsAway: an older register value), 154629196524 (Lists: `retention^.0`) and 154629196523 (RecordOnly: `t:map.0`); the first since a write names the epoch it is sealed under (94b6b53021), the second before it. Not traced.
> Priority: normal
> Tags: engine, tests

Replays (in tools/known_failures.txt but 154629196523):
- `OSIS_ORDER_SEED=69027307855 OSIS_ORDER_LEN=60 cargo test -p osis-engine --test it -- --ignored --exact order::held_set_decides_plain`: Addenda, want a map, got `None`. Passes at 7024e572e5, fails from 94b6b53021 (writes rotate first where left unboxed, or are refused).
- `OSIS_ORDER_SEED=69027307861 OSIS_ORDER_LEN=60 ...`: PartsAway, want `m0`, got `m6`. Fails at 7024e572e5 too.

- `OSIS_ORDER_SEED=154629196524 OSIS_ORDER_LEN=60 ...` (Lists, `retention^.0`) and `154629196523` (RecordOnly, `t:map.0`): fail on main at 6cd0d233b1.

Start with `OSIS_ORDER_SHRINK=1` on each.
