# How far back a removal reaches
> Summary: Study, not a design: the coherent ways to make what users see independent of compaction when a removal can take back writes, what each looks like to a user, what a small exhaustive model showed, and the questions left for Tess.

Evidence for issues/keys-permissions-rethink.md. Nothing here is built or chosen. Claims are marked **proved** (short argument, Detail A), **modelled** (enumerated at the sizes in Detail B), **read** (spec, notes, code) or **guessed**.

## The problem
Three things are wanted (issues/content-rules.md, What waits for the keys rethink):
1. a write others already took in can be cancelled later, as if it had never been made;
2. replaced data is dropped;
3. what a user sees does not depend on whether or when a node compacted.

## Short answer
**The three collide at one point only: a node drops data that was replaced by a write that can still fall.** Every choice is an answer to "when can a write no longer fall?" (proved). There are three answers, and none is free:

| | when replaced data may go | a removal | price |
|---|---|---|---|
| **Hold** | once every device that could still take the replacing write back has signed that it received it | works exactly as its rule says, always | storage waits for absent devices |
| **First receipt** | once one other writer has signed that it received it | never takes back what a writer took in before hearing | two removed parties together can write for ever |
| **Keep** | never, while anyone could be removed | works exactly | storage grows with every rewrite |

Today's rules and "a snapshot stands once commits were dropped under it" both fail 3 (modelled). I found no fourth answer; the ones I tried are in Detail D.

Hold is the only one where removal behaves the same every time and storage is still reclaimed. It is the rule expiry already has: a write is dead only once writes *lasting at least as long* supersede it (spec/crdt.md §4.8). Hold reads "lasting" as "can no longer be taken back".

Vision is not quite silent on 1: a delta "may be unapplied later if judged invalid" (vision/abstract-model.md, Commit).

## Why it comes down to that (proved)
Bob writes `a`. Mallory replaces it with `m`. Carol's node drops `a`. Then `m` is cancelled. A node that kept everything shows `a`; Carol's shows nothing, and if hers was the last copy nobody can show `a`.

So `a` may go only if `m` stands in every future. `m` falls when someone signs a removal that does not name it. For each party who could, either that party has already signed something that binds it to `m`, or the rule says its removal does not count against `m`. In the second case the rule relies on signatures of other parties. Those parties and the author can produce the same signatures after all of them were removed, and nobody can tell. So: **either every party able to take `m` back has signed, or the witnesses the rule accepts can write after their own removal, for good.** Hold is the first, First receipt the second with one witness, and a rule with no witness at all is a removal that stops nothing.

The mirror holds too: a node that drops a *refused* write depends on it never becoming valid. Today a re-grant brings refused writes back "where some node still holds them" (spec/validity.md §2.5), which is the same fault the other way round (modelled).

## The situations
Alice is admin. Bob wrote `a`. Mallory is a writer whom Alice removes. Carol is a writer, Erin a reader, Dave a second admin. `m` is Mallory's write over `a`.

- **S1, the window.** Alice removes Mallory. Later Mallory writes `m`, dated before the removal, and gives it to Carol, who has not heard.
- **S2, honest and offline.** Mallory wrote `m` before her removal. Only Carol received it.
- **S3, a reader only.** As S2, but only Erin received it.
- **S4, the witness goes.** As S2. Dave, who has not received Carol's word for `m`, removes Carol.
- **S5, two removed.** Mallory and Carol are both removed and everyone knows. Mallory writes `m`; Carol signs that she had it in time.

What everyone reads at the end (modelled; "a or m" means it depends on whether Carol's node compacted):

| | S1 | S2 | S3 | S4 | S5 |
|---|---|---|---|---|---|
| Today | **a or m** | m | a | **a or m** | a |
| Hold, the remover's list alone | a | a | a | a | a |
| Hold, Tess's rule (received before the removal's claimed time) | a | m | a | a | a |
| Hold, received before hearing | m | m | a | a | a |
| First receipt | m | m | a | m | **m** |

Under Hold with the list or Tess's rule, Carol in S1 shows `m` until she hears of the removal, then `a` again: a write is still shown and then taken back, but the same way on every node whatever was compacted.

## Hold
**Rule.** A write is *settled* once every device that could sign a removal reaching it has signed a *receipt* naming it; a removal keeps what its writer signed for. Replaced data is dropped only under a settled write. A refused write is dropped at once only if nothing can bring it back, so a re-grant revives nothing (or refused writes wait until their removal is settled). Which unsettled writes survive a removal is a separate choice (the three Hold rows); all three hold 3 (modelled). "Receipt" and "settled" would be new terms. A removal's list and an addendum are receipts already.

- **Tess's rule fits here unchanged.** The window in S1 stops being a conflict: Carol took `m` in but dropped nothing under it, so cancelling it costs nothing.
- **A removed party** can do nothing under the first two rows (modelled). Under "before hearing" it can write through any writer that has not heard, until all have.
- **An honest offline writer** loses what it loses today (first row: all the remover had not received).
- **What a user notices: storage.** Alice's laptop is off for a month. Everything rewritten on her things in that month keeps its old versions, on every node, until the laptop syncs or is unpaired. A 2 GB value rewritten ten times holds 20 GB. A lost phone never unpaired holds everything for good (question 1).
- **Goes** (read and argued, not built): a snapshot that turns invalid and the bodies fetched back after it (spec/validity.md §2.6, spec/history.md §5), the own cover (§1.7), most of a removal's list (only unsettled writes need naming), issues/snapshot-keeps-late-removed-write.md, the second and third cases of issues/covered-drop-final.md.
- **Stays**: lists, addenda (but in the first row), the walk, forks. **Comes**: receipts from every admin device, the settled test at blind stores, bodies kept as "replaced, not settled".
- **Not shown**: removals among admins and forks. A removal of an admin that later falls brings that admin's old removals back, so settled content is safe only if role writes settle too, or the set of devices that must sign is fixed some other way (guessed). In a fork each side would settle alone, and a node that changes side may have dropped what the other side needs (guessed).

## First receipt
**Rule.** A writer signs a receipt for each write of another party it takes in while holding no removal of its author. A write with such a receipt, or named by the removal, stands for good, whatever happens to its writer. Replaced data is dropped once the replacing write has one.

- **This is "1 given up", made exact.** "Accepted" must mean: by a party that can write, shown by its signature, final even if that party is removed later. Weaker readings fail: receipts that fall with their writer fail 3 (modelled, S4), and receipts by readers let any reader put a removed writer's work in.
- **A removed party**: in S1 Mallory's late write stays. Removal reaches a writer only when that writer's node hears. With one more removed party to sign (S5) it never ends. Alice can still revert by hand what she sees.
- **Tess's test.** A removal "works" in S1 only if Carol had heard. That turns on sync, not compaction, but a user may still call it "sometimes".
- **An honest offline writer** loses only what no other writer received before hearing. **Storage** is freed once a second writer has the write.
- **Goes**: content lists, addenda and their window, all that Hold removes. **Comes**: a receipt per write; readers wait for one before dropping.
- **Two writers who took conflicting writes**: both stand and merge. "Two commits on one dot void each other" (spec/commits.md §4) would go, since voiding is a cancel (guessed).

## Do grants and removals need the same answer?
- **Role writes alone are fine today**: none is ever dropped (read), so they can be rejudged for ever without breaking 3.
- **But no clean split follows.** Content is judged from roles, so rejudging roles for ever rejudges content for ever, unless a rule says where content stops listening. That rule is the choice above. Under First receipt the split is exact: content never, roles for ever. Under Hold content listens until it is settled, and the open point is whether roles must settle too.

## What the model showed
One slot; Alice, Carol and Mallory, with Dave or Erin; every schedule to a bound, compaction at any step, backdated writes, Carol removed, a node lost. Each schedule runs with and without its compactions and the nodes are compared at quiet (Detail B).
- Today, "a snapshot stands", and dropping at once under any survival rule: each fails within four steps.
- Hold, all three rows: holds. It fails with one admin's receipt in place of all, and with re-grant reviving.
- First receipt: holds, and a late write shows. It fails if receipts fall with their writer.

## Only Tess can answer
1. Is "replaced data stays until every device that could remove its writer has received the replacement" inside Zero growth?
2. If not: is a removal that two removed parties together can ignore for ever acceptable? Or is growth with every rewrite?
3. Under Hold the claimed-time rule conflicts with nothing. Keep it, or "before hearing" (kinder to honest offline writers, gives a removed party a window)?
4. May a re-grant bring old writes back at all?
5. Is "shown, then taken back, the same on every node" predictable enough, and should a user be told "waiting for Alice's laptop"?
6. Should a removal itself become final once every admin has it?

# Detail

## A. Arguments
Quiet: every live honest node has exchanged all it holds. A reading is a function of the commits held. The reference is the same run with no drop.

**A1 The drop rule.** If node n drops body x because write w replaces it, and some run extending n's view judges w invalid while x is valid, then in the run where n held the last copy of x the reference reads x and no node can. So 3 needs: n drops under w only if w is valid in every extension. The converse (reads equal the reference when every drop is under such a write) is argued for a last-write slot and modelled, not proved for merging types.

**A2 Who must sign.** Let X be able to sign a cut of w's path. Run 1: X signs nothing more. Run 2: X had signed a cut not naming w before w was written, and it has not arrived. n's view is the same unless it holds something X signed after receiving w. If the rule keeps w valid in run 2, it does so on the signatures in n's view, none of them X's. The author and those witnesses can produce the same commits in run 2 with all of them already removed (stamps and receipt claims are theirs to choose). So a rule that settles w without X lets its witnesses write after their removal. The number of witnesses is the only knob: none (a removal stops nothing new), one (First receipt), all cutters (Hold). A majority of admins sits between and needs an agreed count of admins, which is the fork problem again (guessed).

**A3 Refusals.** The same argument with valid and invalid swapped: a refused body may be dropped only if it is invalid in every extension, or a holder is sure to have it when it turns valid. An addendum meets the second (its writer holds what it vouches for, as long as body and addendum travel together). A re-grant does not.

**A4 Roles.** A role commit is never dropped, valid or not (spec/history.md §10), so a role reading at quiet is the reference's whatever the rule.

## B. The model
notes/studies/removal-reach-model.py (Python, no dependencies; `removal-reach-model.py <variant> --<shape>`). A slot with puts and a delete, last write wins. A removal lists what its writer had received from its target. Sync is whole and both ways. Mallory sends each write to whom she likes, always stamped before her removal. Carol may write once. `two`: Alice, Carol. `reader`: plus Erin. `witness`: plus Dave, who may remove Carol, and Carol, once removed, may sign for everything Mallory sent. Checked at every prefix: each node reads as in the run without compaction; nodes read alike.

| variant | survives a removal | replaced data goes | two (8 steps) | reader (6) | witness (6) |
|---|---|---|---|---|---|
| `today` | list, addenda by claimed time, a valid snapshot's copies | under a valid snapshot | fails | fails | fails |
| `stands` | as today, snapshots never fall | same | fails | fails | fails |
| `now-list`, `now-claim`, `now-heard` | list; + addenda by claimed time; + by hearing | under any valid write | fails | fails | fails |
| `settled-list`, `-claim`, `-heard` | same three | under a settled write | holds | holds | holds |
| `settled-one` | as `-claim` | one admin's receipt | (one admin) | (one admin) | fails |
| `taken` | list or any writer's receipt | under a write with one | holds | holds | holds |
| `taken-rejudged` | receipts fall with their writer | same | holds | holds | fails |

States per run: about 100,000 to 1,090,000. The removed Carol signs for all Mallory has sent anyone, alike in both runs; if she signs only for what honest nodes passed her, `taken` turns on whether Alice had dropped a refused body, which the two can arrange anyway. `settled-claim` with re-grant reviving (`--regrant=revive`, `two`): fails in five steps (Alice refuses `m`, drops it, re-grants).

Shortest failures:
- `today`, `stands`: `a` at Alice; Alice removes Mallory; Mallory sends `m` to Carol; Carol compacts. Compacted: `m`. Never compacted: `a`.
- `today` (witness): `a` at Carol alone; Dave removes Carol; Carol, not having heard, compacts. Her snapshot is invalid and `a` is gone.
- `now-*`: `a` at Carol; Mallory sends `m` to Carol; Alice removes Mallory; Carol compacts. `a` is gone.
- `now-heard` (reader): the same at Erin, who cannot vouch.
- `settled-one`: `a` at Dave; Alice removes Mallory; Mallory sends `m` to Dave; Dave compacts under his own receipt.
- `taken-rejudged`: `a` and `m` at Carol; Alice removes Mallory; Dave removes Carol; Carol compacts.

**Limits.** One slot: no merging types, text or sets. Admins are never removed; no forks, paths through holders, links, purge or expiry. One removal per target. Honest admins (a list names all its writer received). A node remembers when it first received a commit after dropping it. Whole sync, so an addendum never arrives without the body it vouches for. Bounds as in the table: a pass is "no failure this small".

## C. Hold: what was left open
- **Who signs.** Every node that can sign a cut on the write's path: admin devices of the thing and of each holder on the path (guessed). Each device of an account counts.
- **Binding.** A remover's list must contain what it signed receipts for. Honest nodes do this by listing what they received; against a lying admin the list would have to be read as including its receipts (guessed).
- **A receipt must not outrun its writer's removals.** A node holding Alice's receipt for `m` but not her earlier removal of Mallory would think `m` settled. The model's whole sync hides this.
- **Receipts vouched by a witness.** A write that stands only by an addendum is settled once the addendum is too (modelled: before this rule, a removed and hostile Carol got a late write settled through an admin who had not heard of her removal).
- **Form of a receipt.** IDs cost 32 B per commit per signing device until settled. Counters were refused for lists because a forgotten commit's counter can be forged into (notes/removal.md, Frontier encoding); a settled write is final, so a second commit on its counter could simply be refused (guessed).
- **Snapshots** would carry settled writes only, and vouch for nothing that can fall. Unsettled bodies travel as commits.

## D. Other answers tried
- **A cancelled write leaves a hole** (it still replaces what it replaced, and shows nothing; the purge design's idea, issues/purge-history-expiry.md). Reads then never need the dropped data. But a refused write must then act on every node, so a removed Mallory can blank anything older than her removal for ever. With receipts added it is First receipt with a smaller prize.
- **A time bound** (a removal reaches back at most T). Fails the razor of vision/arbitrary-values.md: nodes disagree on when a removal arrived, and a device offline longer than T is either ignored or breaks it.
- **One device settles** (an owner). Works, and is a coordinator for storage only: writing stays offline. It ranks admins.
- **An admin seals by hand.** One admin's seal is `settled-one`: another admin's removal can still cut under it.
- **A snapshot says when its writer received each write** (issues/snapshot-keeps-late-removed-write.md). Fixes S1, not S4 or the `now-*` failures.
- **Only the author drops its own replaced writes.** The remover may have received the older one alone.

## E. Not studied
Merging types; purge and expiry beside Hold; blind stores judging settled; forks and side changes; removal among admins; cost of receipts measured; what the engine would lose in lines.
