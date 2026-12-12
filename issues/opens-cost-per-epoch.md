# Opens cost grows with every epoch both sides hold
> Summary: Each side shows and tests a proof of every sync and read epoch of P it holds, and a tester Hits every one the peer's filter shows, so two holders of P's e epochs exchange 4e Hits at first contact, each record keeps 2e proofs of P, and each judgement of the open scans them against what is held, O(e²). Whether an older proof of a class buys anything once a newer one of that class is proven is to check.
> Priority: normal
> Tags: sync

Counted with two scripted readers of one sharing point holding the head and k older epochs each (`reader(&head, &older)`, core/sync/tests/it/opens.rs): 4, 20, 68 and 260 Hits at k = 0, 4, 16, 64. A thing's epochs grow by one per removal or lowering, and a holder keeps them.

Where the cost lies:
- **Wire**: a Hit and its answer per epoch and class each way, in Offers of at most `MAX_OFFER_ITEMS`.
- **Record**: a `Proof` per epoch and class in `proven`, written in P's one `PROVEN` row at each change.
- **Judging** (`Opens::judge_open`): `Adm::holds` scans `shows` and `tests` for each proof, at each change of P, in every record holding a proof of P. An outdated open computes `Engine::superseding_mark` per proven epoch (`Opens::service`).
- A tested claim key adds one proof per head a claim was proven at, held while its claimant keyset is (notes/opens-verdict-design.md, Costs).

What the older proofs buy, to check: the outdated service is the union of what supersedes each proven epoch, and what supersedes a newer epoch of a line is within what supersedes an older one. The difference is the rotations between the two, which a holder of the newer epoch needs only where it lacks their entries and cannot come to hold the head (served whole, it gets them anyway). If that holds, among proofs of one class on one line of rotations only the newest proven one decides anything. Classes differ (a reader lowered to sync, `a_stub_is_served_by_the_sync_credential_beside_an_outdated_read_proof`), as do the sides of a fork and a claim key.

Direction, if it holds: keep it a function of state. A tested credential is owed a Hit while the peer's filter shows it, it is not proven, and no proven credential of its class supersedes it; `proven` keeps per class the proofs no other proven one supersedes. Check against each test of notes/opens-verdict-design.md (What the models showed), with a holder that dropped its newest epoch and a fork's two lines. Short of that, index `Adm::holds` by credential.
