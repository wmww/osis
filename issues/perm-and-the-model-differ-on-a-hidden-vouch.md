# osis-perm and the model differ
> Summary: On the rules of 5272935784 osis-perm and roles-model read 74 of 200,000 random worlds differently, 22 of them in what role a grant gives. The merge gate fails by it. Which side is right is not traced.
> Priority: critical
> Tags: security, perm, tests

`cargo test -p osis-perm --test it -- --ignored kept_as_the_model_reads_it_large` fails (gate at 5272935784, its one failure). By hand: `WORLD=N`, with `kept_in_world`. At 757dca7e0a, before the simpler rules came in, it failed in two worlds; so look at the commits after c46dd2adf3 first.

Both counts are of the same worlds, 1,000,000 to 1,199,999: run to the end, 74 differ. A gate names about 31 of these, as each of its threads (16 here) stops at its second.

- **What a grant gives**, on every side and on some: 22.
  - In 16 osis-perm gives a role that the model does not: 1126708 (the smallest: two commits come at once, nothing trusted), 1032038, 1060180, 1086196, 1091730, 1097976, 1146011, 1155286, 1160516, 1163861, 1168451, 1170106, 1181101, 1185659, 1190516; and 1199366, where the model gives it on some side alone.
  - In 6 the model gives one that osis-perm does not: 1024695, 1050721, 1098555, 1120299, 1198256, 1199041.
- **Which acts stand with nothing trusted, or which are in a fork**: the other 52, as 1000854, 1005351, 1013370.

The default run, of fewer worlds, passes.
