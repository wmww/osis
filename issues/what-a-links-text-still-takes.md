# Whoever holds a link's text still takes joiners out
> Summary: By a leave of the link's actor L dated before the joins, whoever holds a link's text takes everybody's role who joined by it; by a lesser grant dated before a join, it lowers that one to that. Neither shows as a fork.
> Priority: critical
> Tags: security, perm, tess-call

Against spec/links.md, Bounded: "it lowers and revokes no one but L". L's keys cannot be replaced (spec/actors.md §2), but two of L's ordinary acts reach the same end:

- **A leave dated back.** A self-revoke strikes every act on the grant after it that needs more than it leaves (spec/validity.md §1.4, "an earlier taking"), and no word answers that. Run: engine `a_links_leave_dated_back_takes_no_joiner_out`: nodes 2 and 3 joined and node 3 wrote; after the leave neither has a role at any node, and the text is gone.
- **A lesser grant dated back.** A may-grant grant stands only where the grant it is on gives nothing just before it (spec/validity.md §1.3, its condition). One of read, dated before a join at write, stands, and the join falls. Run in roles-model, not in the engine.

Both in roles-model: `who_holds_a_links_key_takes_nothing_by_its_leave_or_a_lesser_grant` (tests/dated.rs). Without these two nothing else was found there in 20,000 runs.

By the rules (read, not run) an account that may only add others can do the same to those it added.

Direction, open. Both turn on what a node had first, which no rule on grants reads today. A word could answer an earlier leave as it answers a later lowering. A may-grant grant could raise what an earlier one of the same actor gave, in place of falling.
