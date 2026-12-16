# Two gaps in the arrival-order tests
> Summary: No fixed history covers a held commit that can no longer be judged, and a part that is bad by itself may be judged differently outside the node closure (guessed).
> Priority: normal
> Tags: engine, tests

osis-engine `order::`.
- **A commit turning unjudgeable** (spec/commits.md §4): a commit held along a path through a thing, then that thing released, so its grants are forgotten. The commit should pend again, and one's own stay held.
- **A bad part outside the closure**: `apply::examine` judges a part bad on arrival while its epoch waits, but not while it waits for its thing (`Reason::Outside`). So such a commit applies its header or waits, where a node holding the thing refuses it. Fix: the same early judgement.

Not checked since 54af1e5ed7.
