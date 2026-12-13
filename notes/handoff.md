# Handoff from Fairlead
> Summary: Project state at the end of coordinator Fairlead's session, for the next coordinator and Tess's direction talk: what is solid, the design-level troubles, and where the open questions are. The next coordinator moves what stays true into its notes and deletes this.

## Where the project stands
- **Design mostly closed.** The lines that kept producing patch after patch are now single rules, built and checked against models:
  - **Verdicts**: every hand-kept wake-up and stale set in engine and sync is a table judged from stamped state (notes/engine-verdicts.md).
  - **Opens**: what a connection owes a peer is a verdict over current credentials and role state (notes/sync-opens.md); joins retry from the node's own state, once per connection.
  - **Pending**: one rule for what keeps a pending copy (a grounded carrier would bring it back), one quiet check shared by both harnesses (notes/pending.md, model core/test/tla/converge/Unjudged.tla).
  - **Own writes**: everything the engine writes on its own is made only at the end of an input (spec/validity.md §5.2 Own writes; core/engine/src/engine/own.rs), checked by a counter held at zero in both harnesses.
  - **Epochs**: the one-door rule (an epoch counts only through its own rotation commit), reviewed adversarially.
  - **Forks**: pending state, held first per seed, exclusion, telling and the writer's check ported from roles-model; sides are judged together, never one against the rest (notes/forks.md); a rotation duty closes one-sided forks at stores (spec/keys.md §13).
  - **Failing devices and peer faults**: a failed durable write closes the node; only local faults can (compiler-enforced boundary).
- **Tests are now the oracle they should be.** Promise board: none untested. Two fresh 160-seed world sweeps in a row passed clean near the end of the session, the first this week. Untested-rule audits (planted faults) covered store, crdt, memo, perm, sync and most of the engine; `tools/mutate.py` attribution fixed twice. The rule "never weaken a test to land" held all session.
- **Gate**: median about 5 minutes, CPU-bound (issues/test-time.md).
- **Issues**: about 156 open, 23 tagged `tess-call`. The work list and the consolidated questions are in notes/priorities.md.

## Design-level troubles
1. **Removed is never held** (notes/principles.md) does not hold, and its build is paused. A removed node keeps a thing's record, role entries, stub entries and (through a holder) sync secrets that a never-granted node lacks. The model (core/test/tla/keys/NeverHeld.tla, notes/never-held.md) found a rule that holds every property at a one-pass first-read cost: secrets the node can compute are for reading only until a pass has heard the unit out, the role is judged over every held role entry then, a reach check, forget whole on a loss, narrow stub coverage. Five workers built at it; step 1 landed, step 2 sits on local branch `never-held-2` (wt23, claimed) with 17 tests failing under real sync and one hang. Each round found real bugs and one design gap (a "complete pass" waited for away peers), so it is not obviously wrong, but it reaches into keys, sync status, opens, links and redeem at once. Side effects waiting on it: seal rows (`bs/`) that are a marker and grow under a flood (notes/growth.md row 1d), the void-grant rule, and the lost-access oscillation seeds. This is the biggest open design problem and the first question for Tess.
2. **Privacy promises broken at the root.** Who sees the roster and What a blind store learns are each broken in several ways by how delivery works (evidence, certificate epochs, wraps, stubs followed upward, guessable addresses). No model checks what a blind store learns. Needs Tess's hold-or-weaken before any fix (issues/roster-shown-past-promise.md, issues/blind-store-learns-past-promise.md).
3. **Work in proportion to change** is broken in about thirty places (issues/work-grows-past-change.md); some are spec rules whose inputs are history by design (removal lists, rotation boxes per holder, evidence), which only Tess's cost goals settle. Measured this session: minting is flat except sync bodies rerun per unit (in flight) and compaction.
4. **Resource limits** are designed, not built (notes/resource-limits-design.md): the hostile-writer floor's "volume bounded" half rests on four questions for Tess. Several fixes this session noted an unbounded flood case that waits on it (hostile showings keeping pending copies, seal rows).
5. **Forks keep finding order bugs.** Every fork rule ported this session had a hole found after building (inert sides, telling, exclusion, roster order), each fixed with the model first. The latest principle (judge sides together) closed two at once; watch whether new seeds keep coming. A user may have to choose a side twice when one choice makes another fork matter (by design; it always settles).

## How the session worked
- Patterns, not seeds: when a shape recurred (pending at quiet, mid-input writes, side judgement, event-driven retries) a study found the one rule and a build replaced the patches; fresh sweeps then went quiet. Point fixes on the same shape a third time are the signal.
- Model first for keys, forks, removal and convergence; several of the coordinator's own picked rules were wrong and the model said so.
- Decided without Tess (all recorded in their issues): held-first exclusion rule, store-sides rotation duty, the pending copy carried while shown, rejoin once per connection, fork-side header by section, one fork per conflict, snapshot work order, and seven recommended directions untagged.

## In flight at handoff
See the end of this session's report; the next coordinator checks `wt list` and git log for what landed after this note.
