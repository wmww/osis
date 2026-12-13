# The osis world storms after a crash and a failing device beside a fork
> Summary: `promises::promises_hold_of_any_history_plain` seed 129050663643 storms (`ManualNet`: 2001 deliveries with the clock standing, 4 queued) after a history with a fork, restarts, a device crash and a device failing. Fails on 15f450ac7d too (before own writes). Untraced.
> Priority: normal
> Tags: sync, tests

Found by the own-writes review gate.

- Replay: `OSIS_WORLD_START=129050663643 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`
- Steps: `[Mint(1), Write(1, 0, 1), Write(1, 0, 0), Quiet, Write(1, 0, 1), Contact(0, 3), Share(1, 0, 3, Write), Write(3, 0, 0), Share(1, 0, 3, Write), Write(1, 0, 0), Fork(0, 1, 2, 130201), Share(2, 0, 0, Write), Write(3, 0, 0), Write(3, 0, 0), Write(3, 0, 1), Clear(0, 0, 1), Write(3, 0, 0), Write(3, 0, 0), Hold(2, 2, 0), Quiet, Restart(0), Remove(2, 0, 0), Share(1, 0, 3, Write), Write(3, 0, 0), Write(3, 0, 1), Write(3, 0, 1), Write(3, 0, 0), Hold(0, 3, 0), Restart(2), Device(3, 3, Crash), Device(1, 0, Fail), Advance(1942340)]`
- Next: trace it (`OSIS_NODE_TRACE=all`, notes/test-harnesses.md, Storms and oracle fixes) and print the two rules undoing each other; issues/late-joiner-contact-storm.md is another storm, its relation unknown.
