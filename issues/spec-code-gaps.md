# Spec rules without code or test, and code rules without spec
> Summary: Per spec file, rules unbuilt, contradicted or untested, and code enforcing what no spec states, each with a line of judgement: a second implementation built from the spec would differ from ours at each.
> Priority: normal
> Tags: tests, spec, engine, perm

Judgement in brackets. Line numbers drift; grep the quoted words.

## spec/validity.md, spec/links.md
- The §5.2 Sides and §1.8 items below are settled in roles-model, each rule with a control failing (`Sides::Received`: held first by arrival, `choose` dropping `against`, `countered`); left is the §1.8 item below. The told counter-removal and "cannot stand beside" are reachable without a removed admin writing: two admins removing each other concurrently (as `sides::tests::junk_signed_with_no_authority_joins_no_fork` sets up).
- §5.2 The counter-removal is told: only roles-model builds it (`countered`); `Engine::forks` lists none. Ported (a node's trusted writes' seeds that are lowerings of another holder's grant, each whose choice changes the reading: one switch each), it lists two entries for a two-party fork at a node with a side, which the API and its tests read as one fork per conflict (the world driver's switch, `sharing::forks_listed_told_and_chosen`, engine and sync `forks::` tests): settle how it is shown first. [Medium.]
- §5.2 Held first, "no recorded lowering cannot stand beside R": `sides::held_first` reads every recorded side, untrusted ones (Its own's "not trusted", a choice of the holder's side) included; roles-model's `Sim::stood` reads the trust set alone. They differ where an untrusted record cannot stand beside R. Settle which the spec means, by model. [Low.]
- §1.8: the list is built (`Engine::writers_list`), but the writer still refuses a removed admin's counter-removal, a writer rule no spec states (tests write one past it, `skip_writer_rules`, as `sides::tests::counter_removal`): `lower_in` judges the author's admin (and `writers_list` its path) in its walk without the lowering trusted. Left: judge both with the lowering trusted (a trial, as `own_spans`), and the rotation such a removal carries from that side: its epochs are those of the reading trusting it, which the node does not read until the commit exists (build it in a trial trusting a stand-in, then commit with that rotation). [Large.]
- spec/links.md §2 Redeem, a link ended once every route refused L's claim key: unbuilt (issues/waits-on-a-designated-node.md, Ended link every source refuses). [Medium.]

## spec/sync-opens.md
- §4 Wanted answers an ask "with an open on the connection, open at both sides"; `Opens::answer_asks` answers by this side's open alone. [Spec wrong, or a rule missing: decide which.]
  **Code**: a claimant that proved a claim key of P (this side's open by a shown claim key) is answered Found before, or without ever, stating P open: it does not follow P until the Found names it. Requiring the peer's statement (tried, with asks judged again as the peer states P open) leaves `keep::an_attach_costs_its_size_only_toward_blind_stores_of_the_enclosing_bag` without its commit: the asker never states open the point that covers what it asks.
  **Direction**: state the rule the flow needs (an ask is answered by this side's open, whatever the peer states) and what it tells a peer whose proof is all the open rests on (a removed holder still in `proven` learns the chain of a thing it names under P), or make the asker state P open before it follows.
