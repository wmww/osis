# A removed key's writes show where no node holding the removal syncs
> Summary: Removals travel lazily (notes/write-path.md §2, D1 to D3): a thing no remaining member writes, whose readers are served only by stores no node holding the removal syncs, shows the removed key's later writes as valid until such a node syncs it. Whoever holds a removed key can use it. The retired held-model counted it as the gap.
> Priority: normal
> Tags: security, sync

**What happens.** X removes key K from A. K wrote D through [A] before, and writes D again after. D's readers drop the later write only once the removal reaches D, and it reaches D only where an honest node syncing D holds it, whatever that node's role (a reader logs it deposited: spec/sync-judgement.md §2 Logging certificates): as evidence of a write it judges there (D1), in D's keyset at D's next rotation (D2), under the holder's unit and those whose keys open it (D3). Where no honest node syncs A (or another unit holding the removal) together with D, D's readers show K's later writes valid. spec/overview.md, Threat model words a removal as binding the nodes that receive it; that is causality, not a reason for a removal never to reach readers that keep receiving the removed key's writes.

**The model.** The retired held-model's evidence (`git show a3678cccca:core/test/held-model/README.md`) judged each unit's reader against World::reference and counted where it differs from the node holding everything (World::gap); hand worlds spec_evidence::gap_a_removal_no_node_holding_it_brings_leaves_the_write_showing, spec_delivery::reach_*, spec_gaps::gaps_a_removal_on_a_path_through_a_read_hop_is_the_gap_once_it_decides; notes/reference-models.md, evidence 38, 41 (logging by readers halves the worlds with the gap; what is left needs a node holding both).

**The engine.** A reader holding the removal brings it to a writer behind a store, where the removed holder is on the unit's roster (osis-sync `reach::a_reader_holding_a_removal_of_a_holder_logs_it_in_the_unit`) and where it reaches the unit only as a lowering a holder's keyset carries (`reach::a_reader_holding_a_removal_on_the_path_logs_it_in_the_unit`).

**Candidates for the rest.** Eager delivery by the remover is out (no designated node may be needed online). Nothing found closes it without a node holding both.
