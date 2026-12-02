# Every rotation re-writes every departure name the thing ever had
> Summary: A rotation's history boxes name every grant write on the thing that lowered a holder or applied nothing giving one a role (spec/crypto.md §4 Names), with no reset point, so each rotation and each grant's or re-seal's copy carries O(lowerings ever): about 80 B each, 80 KB per history box per role at 1000 departures, O(departures²) over a chat's life.
> Priority: low
> Tags: keys, performance

A face of issues/work-grows-past-change.md.

Nothing resets the list, and every history add and every grant's or re-seal's history box copies it; notes/test-scale.md Scale lets a long-lived thing grow modestly with the role changes made on it, not re-write them per rotation.

**Proposal (a design step).** Simplest bound consistent with depth 0: chain coverage through supersedes. A rotation to e names only the departures it knows that no epoch e supersedes (spec/crypto.md §4 Supersedes, read from e's rotation commit) already covers at the rotator; Covers becomes "e names it, or e supersedes an epoch established at the node that covers it" (recursive, memoized per epoch). Why it is sound: the rotator used each superseded epoch only once established, so it held every commit that epoch names (Met) and boxed no departed holder at e. Cost: Covers walks the supersedes chain (O(rotations) per thing once, cached), and a fork or a node missing an old rotation commit falls back to "not covered" (a re-rotation, as today for unmet names). "Name only the first target" does not bound anything (it trims the audit-drop bullet only). Needs spec/crypto.md §4 (Names, Covers), osis-keys `covers`, engine `rotation/departures.rs::names`, and the TLA rotation model (`no departed holder reads`) re-run with forks and missing rotations before it is built.

**A cut the pin allows** (notes/keys-establishment.md, Coverage): coverage reads only each holder's tail (its writes after the newest applied one giving the most it ever held), so names could be cut to the lowerings and void writes in those tails: one or two per holder that ever left, not one per lowering ever. Establishment then requires fewer named commits held; check that against the Established rule (a node using an epoch never lacks a lowering of a departed holder the rotator held: the tail's) and Tail.tla before building.
