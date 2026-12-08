# davit-snapshot-3b-review
> Summary: merge-branch land's reread counts replays of `rate:` lines main has since removed as NEW-TEXT.

`merge-branch land` reread the gate's summary against main's list: the gate had replayed eight `order::held_set_decides_plain` `rate:` lines from the branch's older list, which main removed meanwhile (aae9375ae2, aafae2e737); with those lines gone, each replay showed as NEW-TEXT, so a gate whose only real NEW had since been listed on main needed `--fixed`. Fix: the reread drops replays whose line the merged list no longer has.
