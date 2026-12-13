# Spec rules without code or test, and code rules without spec
> Summary: Per spec file, rules unbuilt, contradicted or untested, and code enforcing what no spec states, each with a line of judgement: a second implementation built from the spec would differ from ours at each.
> Priority: normal
> Tags: tests, spec, engine, perm

Judgement in brackets. Line numbers drift; grep the quoted words.

## spec/validity.md, spec/links.md
- The §5.2 Sides and §1.8 items below are settled in roles-model, each rule with a control failing (`Sides::Received`: held first by arrival, `choose` dropping `against`, `countered`); left is the port. Held first is the spec's rule per fresh seed: the simpler one at fork detection fails roles-model's story (control `-at-fork`). The told counter-removal and "cannot stand beside" are reachable without a removed admin writing: two admins removing each other concurrently (as `sides::tests::junk_signed_with_no_authority_joins_no_fork` sets up).
- §5.2 Held first records R trusted at the update that brings another party's seed of R, fork or not; `sides::after_update` judges only the update's forks, so a lowering that becomes a fork later (its seed void then, applying after some other change) gets no side where the spec trusts it. [Low.]
  **Rule**: Held first fires when the commits taken in between two readings bring a seed S of held lowering R and the reading before applied R; nothing requires R's trust to change the reading at that update.
  **Code**: `sides::after_update` walks `Timeline::forks()` only and `held_first` needs S in that update's `fresh`. If S is void when it arrives (its author's authority ended by another lowering), R is no fork then and nothing is recorded; when a later update makes S apply (that other lowering voided, or a user choice), R becomes a fork with no fresh seed: no side, the walk's.
  **World**: admins H, X, Y of g. Y removes X; X's backdated removal S of H (seed of H's held removal R of X) arrives at node N after R, void through Y's removal. Later Y's removal goes void (a fork Y loses at N). N: spec trusts R (H stands); code records nothing (S applies, H removed).
  **Fix shape**: judge held first per fresh remote grant-class part over every held frontier-carrying lowering it seeds (the walk's `seeds_alone` inverted), not over the update's forks (roles-model `Sim::stood`, F2).
- §5.2 The counter-removal is told: only roles-model builds it (`countered`); `Engine::forks` lists none. [Medium: port the model's rule.]
- §5.2 "cannot stand beside" and choosing R dropping the others: unbuilt (`sides.rs` comment); "Its own" records lazily, equivalent only while that is unbuilt. [Medium/large, together; notes/perm-paths.md Read short of the spec.]
- §1.8: the list is built (`Engine::writers_list`), but the writer still refuses a removed admin's counter-removal, a writer rule no spec states (tests write one past it, `skip_writer_rules`): `lower_in` judges the author's admin in its walk without the lowering trusted. Left: judge it with the lowering trusted (Its own, recorded at write, not lazily at `sides::after_update`), and the rotation such a removal carries from that side. [Large.]
- spec/links.md §2 Redeem, a link ended once every route refused L's claim key: unbuilt (issues/waits-on-a-designated-node.md, Ended link every source refuses). [Medium.]

## spec/sync-store.md
- §6 Delete, Status: an item whose signature verifies under no head write key gets 1 by the spec; `Store::take_delete` answers 9 where it verifies under the write keys of the head served before. [Low: 9 is the code a stamp under a superseded key gets (§6 Taking a stamped entry); state it for Delete too, or answer 1.]
