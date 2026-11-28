# sheave-p17-reds
> Summary: the differential issue's seed table had fallen behind main, so checking "no other seed changes" needed a full branch-and-main run.

- issues/differential-full-size-classes.md said "each seed below fails on main", but main also failed full-size 9, 52, 68 and 82, and 45 with another message. A branch run alone could not tell new failures from old ones: I built main's binary too and ran all 100 full-size seeds on both sides (about 15 minutes in a hold). Would have prevented it: whoever lands a change that moves differential seeds reruns the 100 and updates the table, or the gate's base replay records the full-size failing set somewhere a worker can diff against.
