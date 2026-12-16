# Never held: when a node takes a thing's secrets
> Summary: The rule that makes Removed is never held (notes/principles.md) hold over a thing's secrets ladder: open role entries with every secret the node can compute, for reading only; take at the end of a complete pass, only where every held role entry opens; forget whole on a loss to none; serve a thing's stub to a holder's readers only up to that holder's end. Model: core/test/tla/keys/NeverHeld.tla.

## The problem
A node's role on thing T is read off T's role entries, and the role entries go under T's sync roles secret (spec/keys.md §7). So the node needs a secret of T to learn whether it may hold one. Secrets reach it three ways: a claim (its box in the commit boxing it, opened by its own key with no secret of T, spec/wire.md §5 Claim blocks), a box to a holder it reads, and derivation from the mint admin's (spec/keys.md §3). Taken at once, any of them lets a node read on a role its sources ended before it joined (a reader of T's mint admin derives on the record alone, before the lowering of the record grant opens); with drop-whole on a loss, that loops (drop, be served the record again, derive again). Gating the take behind a pass without letting the node open anything first fails too: the entries the pass gave stay sealed, and the node judges on what it opened before (issues/removed-holds-what-never-held-lacks.md has the built attempts).

## The rule
1. **Open for judging with everything computable.** A node opens T's role entries with every secret it can compute from what it holds: its claims, boxes to holders it reads, derivation from a mint admin it reads, and the history entries those open. These are reading-only secrets (spec/keys.md §9): they open and prove opens to fetch (an older sync epoch's proof is served that epoch's entries, spec/sync-opens.md §6), and give no role.
2. **Take only at the end of a complete pass, judged over every held role entry.** A complete pass of T's thing unit (spec/sync-status.md §1: heard out, so it holds what its sources serve it now) that ends with every credential of T's unit it holds taken by its sources: the open exchange (filter, test, Hit; spec/sync-opens.md §5) settled on each connection. A source serves by the proofs it took, so a pass ending before a new proof is taken may miss what that proof is served; the end waits for the exchange. Then it takes exactly what its role over all the role entries it holds gives, and drops what that role does not give. Between passes it changes nothing.
3. **Every held role entry opens and every epoch they name is reached, or the node holds nothing.** A node whose role entries do not all open, or that is not boxed at a sync epoch they name, is overlooked or removed and cannot tell which; it holds no secret of T until re-sealed. Without this a node removed under an epoch it never reached (overlooked by a rotation, then removed) keeps its old secrets for good: the removal's certificate copy lies at its grant commit's epoch, which a node joining late never reached either.
4. **A loss to none forgets T whole**: secrets, content units with their presence rows, held role entries. What a source still serves the node is fetched again and held as any node would hold it.
5. **Judged to hold nothing, the node stops proving with reading-only secrets, and once its sources took that, drops the entries its coverage and taken secrets are not served**; it proves with them again only once a new entry arrives. Else its own old claim, inside entries its coverage serves, keeps proving an old epoch and serves it its own removal for good; and dropped before its sources took the withdrawal, the entries are served again, each a new entry, and it loops.
6. **A stub is served to a holder's readers only up to the write ending that holder's grant** (narrow coverage): the readers of the mint admin get T's role entries up to the record grant's lowering, the readers of a holder H up to H's last end. A direct grantee's own ended grant serves it nothing: its own older proof (rule 1) is served its removal while it holds a secret, and after the drop nothing.

A never-held node follows the same rule and holds the same: no marker.

## Cost
- **First read: one complete pass** of T's thing unit after the grant (the node may fetch T's content meanwhile by reading-only proofs, but reads none of it). A pass whose own entries reveal a new proof costs one more pass; only a removed node meets that.
- **An overlooked holder** (a rotation made without its grant) holds nothing of T until re-sealed: it drops and fetches again. Rare (spec/keys.md §13 re-seal duty).
- Coverage ends with the holder's grant: a per-entry service judgement within an open, as outdated service is (spec/sync-opens.md §6: per open and unit, which entries are up to the ending write, and a mark that moves with it). Today coverage is per unit (`stub_covering`, a set of sharing points naming the unit); nothing in osis-sync bounds a stub's service per entry.

## Results (NeverHeld.tla)
World: T minted with admin M; holder H; node N reading M and/or H or neither; up to 4 writes after the mint (grant N at sync or read, remove N, grant H, remove H, lower the record grant, a rotation overlooking N, a re-seal), N joining at any point. Properties at quiet (`Settled`): N's secrets, content units and presence rows equal those of a twin given N's roles now (`QSecrets`), its held role entries (`QHeld`) and what it opens (`QOpens`) too; no loop (`NoLoop`); never reading on a role ended before N joined or forgot T (`Bound`); first read within `LMax` passes after the last write (`Latency`); quiet reached (`Live`, at 3 writes).

| rule | result |
|---|---|
| today (no gate, keeps the stub) | reads on the record with the lowering at its sources (`Bound`); keeps the stub's entries at quiet (`QHeld`) |
| third option (no gate, drop whole) | `Bound`; loops (`Live`) |
| gate as built (no opening before the pass) | judges on the record, the lowering held but sealed (`Bound`); loops |
| (a) two stages | two passes (`Latency`); loops by a claim's stored sync secret under ever-coverage; keeps secrets where removed under an epoch it missed |
| (b) roster key | fails as (c) without rule 3 does: a removal under an epoch the node missed is never served it, so no key opens it; with rule 3 it adds nothing to (c) but a key |
| **(c) the rule above** | **passes (5 entries; `Live` at 4); first read within one pass** |
| (c) without the reach check (rule 3) | keeps secrets where removed under an epoch it missed (`QSecrets`) |
| (c) proving with taken secrets only | reads after its removal, its pass missing the entry its own old claim would have fetched (`Bound`) |
| (c) judged at once | `Bound` |
| (c), taken at once once a pass judged since N began following (`fixFirst`) | `Bound`: removed before it joined and judged none, then granted sync, N is served its old read grant (the new grant's coverage) before the removal, and reads. A pass whose own entries gave a new proof is not one, whatever passes came before |
| (c) with ever-coverage | a removed node is served the entries for good (`QHeld`) |
| (c) with coverage by roles now | a reader of a derived role never learns the lowering (`QSecrets`) |
| (c) without certificate copies | passes: rule 3 covers what they would |
| (c), a source serving by the proofs it took, the pass ending once they are taken (`Lag` settled) | passes (5 entries; `Live` at 4, 22 steps) |
| (c), the pass ending once heard out alone (`Lag` naive) | `Bound`: joining after its removal, N is served M's coverage up to the lowering and judges before its claim's older proof is taken, so never holds its removal |

Counts and configs: core/test/tla/keys/README.md (Never held).

Premises, checked: a claim opens the commit carrying it with no secret of T (spec/wire.md §5, `W` holds the blob and section keys); a node derives with no timeline of T held (`rotation::lost::may_derive`); a stub is served for every holder a grant ever gave a role (`Core::stub_covering_now`); role parts open only under a sync roles secret and a derived-role reader has no claim at T (the built gate's trace, the issue); a sync secret held for reading only, at an epoch older than the head, is a credential of T's unit (shown, tested, outdated at its epoch) and signs no deposit (`flows::a_reading_only_sync_secret_proves_an_open`; `credentials_of` lists every held secret); a complete pass ends heard out by the service as it stands, and a new proof is served only after the open exchange takes it (spec/sync-opens.md §5; modelled as `Lag`, rule 2).

## Built, and what the engine lacks
- **Built: undecided** (spec/keys.md §15 Undecided; `rotation::undecided`, `EpochInfo::undecided`). A thing whose record is held is undecided until a complete pass of its thing unit begun after its last role arrival ends (rows a load reads before the secrets, so not the node closure: a thing never followed stays undecided). Meanwhile `ingest_view` holds what applied boxes give and the roles do not, and the history those open, for reading only, as the whole `secrets.0` state gives them (a load reads it whole): while any is held every read is whole (`ingest_secrets_keys`), and where undecided-ness moves (an arrival, a pass, a pass forgotten) the thing is read whole if it holds any or its boxes give what its roles keep out (`waits::held::undecided_moved`). Taking is still immediate (`may_take_role`); rule 2 moves it to the pass end.
- **Lacking: derivation and claims for reading only.** Derivation takes where `may_derive` lets it (no timeline held among them); a claim gives by `claimed::gives`. Rule 1 holds both for reading only until a pass judges.
- **Lacking: a pass ended with its proofs taken.** The engine notes complete passes per unit (`note_complete_pass_now`); osis-sync knows per connection whether the open exchange settled (`acked_pos` past `changed_at(P)`, no Hit unanswered). Rule 2's end needs both.
- **Lacking: per-entry stub service** (Cost above).

## What it deletes
- spec/keys.md §15: the From a claim exceptions (a claim gives reading-only secrets until a pass judges); "a node derives so also while it holds no role commit"; under Lost access, keeping the role parts a blind store opens, and the sync secrets kept "beyond the grants it holds" and "of a node holding none of the thing's grants" (a loss to none forgets whole).
- Engine: `may_derive`'s derive-with-no-timeline, `claimed::gives`' exceptions and `over_held`'s claimed branch; `stub_covering_now`'s ever-coverage becomes coverage up to the holder's end.
- The two-stage proposal (sync after one pass, read after a second): the entries the first pass gave are held already, so opening them with a computed sync secret needs no second pass.
