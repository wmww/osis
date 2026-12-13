# Own writes other than addenda may be made partway through a delivery's batch
> Summary: Addenda wait for a delivery's batch end (`Engine::end_batch`), so none reads a reading partway through it (spec/validity.md §5.2 No order, no side). The other own writes a transaction's end makes, covers (`retention::replace`) and re-snapshots (`retention::resnapshots`), still run in each of the batch's steps; untested whether one can read one lowering of a fork the batch brings both of.
> Priority: low
> Tags: engine

Cause guessed, by reading: both are acted on at every transaction's end, a sync delivery taking its entries over several. The shape that waited for good with addenda (world seed 759113532425): a write made between the two lowerings of a fork, under an epoch rotated on the first, excluded on the side the node takes. A cover of a body a side's write replaced, made mid-batch, would wait so.

A tried test (forks.rs's `one_delivery_writes_nothing_partway_through` with a purge-on-replace `x` and a write by b over it in the batch) made no cover mid-batch, so the cover gate was not kept. Direction: find a shape that writes one (a probe counting own commits per step of a batch), then gate it as `flows::addenda::write_owed` is (`Core::batch`, `Core::owed_after_batch`), each with a test.
