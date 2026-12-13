# Spec rules without code or test, and code rules without spec
> Summary: Per spec file, rules unbuilt, contradicted or untested, and code enforcing what no spec states, each with a line of judgement: a second implementation built from the spec would differ from ours at each.
> Priority: normal
> Tags: tests, spec, engine, perm

Judgement in brackets. Line numbers drift; grep the quoted words.

## spec/validity.md, spec/links.md
- The §5.2 Sides and §1.8 items below are settled in roles-model, each rule with a control failing (`Sides::Received`: held first by arrival, `choose` dropping `against`, `countered`); left is the port. The told counter-removal and "cannot stand beside" are reachable without a removed admin writing: two admins removing each other concurrently (as `sides::tests::junk_signed_with_no_authority_joins_no_fork` sets up).
- §5.2 The counter-removal is told: only roles-model builds it (`countered`); `Engine::forks` lists none. [Medium: port the model's rule.]
- §5.2 Choosing R drops no record that cannot stand beside R (`sides::choose_in`; the lookup is built, `Timeline::cannot_stand_beside`, read by held first); "Its own" records lazily, equivalent only while that is unbuilt. [Medium/large, together; notes/perm-paths.md Read short of the spec.]
- §1.8: the list is built (`Engine::writers_list`), but the writer still refuses a removed admin's counter-removal, a writer rule no spec states (tests write one past it, `skip_writer_rules`): `lower_in` judges the author's admin in its walk without the lowering trusted. Left: judge it with the lowering trusted (Its own, recorded at write, not lazily at `sides::after_update`), and the rotation such a removal carries from that side. [Large.]
- spec/links.md §2 Redeem, a link ended once every route refused L's claim key: unbuilt (issues/waits-on-a-designated-node.md, Ended link every source refuses). [Medium.]

## spec/sync-opens.md
- §4 Wanted answers an ask "with an open on the connection, open at both sides"; `Opens::answer_asks` answers by this side's open alone. [Spec wrong, or a rule missing: decide which.]
  **Code**: a claimant that proved a claim key of P (this side's open by a shown claim key) is answered Found before, or without ever, stating P open: it does not follow P until the Found names it. Requiring the peer's statement (tried, with asks judged again as the peer states P open) leaves `keep::an_attach_costs_its_size_only_toward_blind_stores_of_the_enclosing_bag` without its commit: the asker never states open the point that covers what it asks.
  **Direction**: state the rule the flow needs (an ask is answered by this side's open, whatever the peer states) and what it tells a peer whose proof is all the open rests on (a removed holder still in `proven` learns the chain of a thing it names under P), or make the asker state P open before it follows.
