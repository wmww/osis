# Order property: an owed fixed history and a guessed gap
> Summary: osis-engine `order::` properties: no seed known to fail on main; owed: a fixed history of a held commit turning unjudgeable; guessed: a bad part outside the node closure judged unlike at a node holding the thing whole.
> Priority: normal
> Tags: engine, tests

## No fixed history of a commit turning unjudgeable
No fixed history covers a held commit pending again once every part turns unjudgeable, nor an own commit staying held at its author meanwhile (spec/commits.md §4 Unjudgeable): the two that did rested on removed delete keys. The trigger left (guessed, not probed): releasing a thing forgets its record and role commits (spec/history.md §12 A released thing), so a held commit whose stated path runs through a grant on that thing turns unjudgeable. One is owed: a commit held along a path through a thing outside the node closure, then that thing released.

## A bad part outside the node closure (unseen, guessed)
`apply::examine` judges a part bad by itself on arrival while its write epoch waits (`bad_alone`), but not while it waits for its thing to enter the node closure (`Reason::Outside`): such a commit applies its header, or pends whole, where a node holding the thing whole refuses it as bad input. No seed shows it yet; the fix is the same early judgement for `Outside` parts (their record is held, so they hash).
