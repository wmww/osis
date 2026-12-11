# A party removed on a side has its writes held there, waiting
> Summary: A fork party's writes under its own rotation are invalid on the other side (its author removed there), yet now wait there as excluded, kept whole and unbounded, instead of dropping as invalid: the party it removed can fill every node of the other side's storage. Roles are layer 1 and exclusion layer 2 (notes/forks-principle.md, The idea), so invalid should win.
> Priority: normal
> Tags: engine, security

Cause checked: `apply::part_wait` judges `epoch_waits` before the part's validity, and since `Core::keyset_excluded` the other party's epoch waits on this side (its keyset held only invalid, naming the defeated lowering). Before, that epoch was unrecorded, so the write was judged and dropped as invalid with no body (spec/history.md §10), and fetched again once a switch made it valid (spec/validity.md §5.2 A side is an answer). Engine tests now pin the waiting form: `forks::late_choice_takes_in_what_the_default_excluded`, `forks::a_part_excluded_again_waits_as_one_excluded_throughout`, `forks::a_part_never_received_excluded_waits_once_it_comes`.

A writer valid on both sides writing under the other side's epoch is excluded and waits, as the model says; its writes cost what any valid writer's do. The party removed here is a removed writer: without a fork its later writes drop as invalid, and property 7 (No gain by a fork) gives it nothing new here.

Direction: a content part whose author is not a valid writer in this node's reading is judged invalid whatever its epoch (spec/commits.md §4 to say which wins), judged again on a switch; the three tests go back to dropped and fetched. Unbounded pending storage in general: issues/resource-limits.md.
