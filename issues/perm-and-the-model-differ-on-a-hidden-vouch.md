# osis-perm and the model differ
> Summary: On the rules of 5272935784 osis-perm and roles-model read at least 31 of 200,000 random worlds differently, 8 of them in what role a grant gives. The merge gate fails by it. Which side is right is not traced.
> Priority: critical
> Tags: security, perm, tests

`cargo test -p osis-perm --test it -- --ignored kept_as_the_model_reads_it_large` fails (gate at 5272935784, its one failure). By hand: `WORLD=N`, with `kept_in_world`. It agreed in all but two worlds before what a word and a leave do was last changed (commits after c46dd2adf3), so look there first.

- **What a grant gives**: 1126708 (the smallest: two commits come at once, nothing trusted), 1032038, 1050721, 1091730, 1163861, 1168451, 1181101, 1190516. In all but 1050721 osis-perm lets the grant give its role on every side and the model on none.
- **What is open in a fork, and on which side**: the others, as 1000854, 1005351, 1013370.
- **From before**, not looked for since: 1174842 and 1007307, a vouch or grant write that the model takes for hidden and osis-perm does not.

The default run, of fewer worlds, passes.
