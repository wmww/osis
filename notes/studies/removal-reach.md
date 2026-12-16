# How far back a removal reaches
> Summary: Study, not a design: the ways to make what users see independent of compaction when a removal can take back writes, what each looks like to a user, what a small exhaustive model showed (a valid witness with fetching back breaks), and the questions left for Tess.

The rule stays as it is: received before the removal's claimed time (issues/content-rules.md, A cancelled write and what it replaced). This study asked for more, that compaction never matter at all, and found what that would cost. Read it for its cases and models; First receipt is not taken, as a removed party could then write on by backdating.

Evidence for issues/keys-permissions-rethink.md. Nothing here is built or chosen. Claims are marked **proved** (short argument, Detail A), **modelled** (enumerated at the sizes in Detail B), **read** (spec, notes, code) or **guessed**.

## The problem
Three things are wanted (issues/content-rules.md, What waits for the keys rethink):
1. a write others already took in can be cancelled later, as if it had never been made;
2. replaced data is dropped;
3. what a user sees does not depend on whether or when a node compacted.

## Short answer
**The three collide at one point only: a node drops data that was replaced by a write that can still fall.** Every rule answers "when can a write no longer fall?" (proved). Three answers keep 3 whole:

| | when replaced data may go | a removal | price |
|---|---|---|---|
| **Hold** | once every device that could still take the replacing write back has signed that it received it | works exactly as its rule says | storage waits for absent devices: **ruled out** |
| **First receipt** | once one other writer has signed that it received it | never takes back what a writer took in before hearing | two removed parties together can write for ever |
| **Keep** | never, while anyone could be removed | works exactly | storage grows with every rewrite: **ruled out** |

Hold and Keep are ruled out by Zero growth (vision/perf.md): a device that never returns would hold replaced data for good. That leaves First receipt, or a rule that gives up a part of 3. **A valid witness, and fetching back** is such a rule. The proof below says it cannot keep 3 whole; the model says where it gives: in more places than its claim allows (below).

Today's rules and "a snapshot stands once commits were dropped under it" fail 3 (modelled). Vision is not quite silent on 1: a delta "may be unapplied later if judged invalid" (vision/abstract-model.md, Commit).

## Why it comes down to that (proved)
Bob writes `a`. Mallory replaces it with `m`. Carol's node drops `a`. Then `m` is cancelled. A node that kept everything shows `a`; Carol's shows nothing, and if hers was the last copy nobody can show `a`.

So `a` may go only if `m` stands in every future. `m` falls when someone signs a removal that does not name it. For each party who could, either that party has already signed something that binds it to `m`, or the rule says its removal does not count against `m`. In the second case the rule relies on signatures of other parties. Those parties and the author can produce the same signatures after all of them were removed, and nobody can tell. So: **either every party able to take `m` back has signed, or the witnesses the rule accepts can write after their own removal, for good.** Hold is the first, First receipt the second with one witness, and a rule with no witness at all is a removal that stops nothing.

The mirror holds too: a node that drops a *refused* write depends on it never becoming valid. Today a re-grant brings refused writes back "where some node still holds them" (spec/validity.md §2.5), which is the same fault the other way round (modelled).

## The situations
Alice is admin. Bob wrote `a` and his device is gone. Mallory is a writer whom Alice removes. Carol is a writer, Erin a reader, Dave a second admin. `m` is Mallory's write over `a`.

- **S1, the window.** Alice removes Mallory. Later Mallory writes `m`, dated before the removal, and gives it to Carol, who has not heard.
- **S2, honest and offline.** Mallory wrote `m` before her removal. Only Carol received it.
- **S3, a reader only.** As S2, but only Erin received it.
- **S4, the witness goes.** As S2. Dave removes Carol before she hears of Mallory's removal.
- **S5, two removed.** Mallory and Carol are both removed and everyone knows. Mallory writes `m`; Carol signs that she had it in time.

What everyone reads at the end (modelled; "a or m": by whether Carol's node compacted):

| | S1 | S2 | S3 | S4 | S5 |
|---|---|---|---|---|---|
| Today | **a or m** | m | a | **a or m** | a |
| Hold with Tess's rule (received before the removal's claimed time) | a | m | a | a | a |
| First receipt | m | m | a | m | **m** |
| A valid witness, fetching back | m | m | a | **a or m** | a |

## A valid witness, and fetching back
**Rule as modelled.** A removed party's write stands while the removal lists it or a writer not removed took it in before hearing of the removal, said by an addendum or by a snapshot carrying it. A witness removed without its word being listed takes the write down with it. A snapshot is a write: it can be taken in and vouched for like any other. A node drops replaced data only under a valid write it took in itself, and fetches it back when that write falls. A re-grant revives nothing.

**The claim** was: whenever `m` falls, every standing writer that ever held `a` still holds it, so `a` is lost only when its last copies were with removed parties, readers or dead devices. **It breaks** (modelled; two replaced values in a row, a snapshot of a snapshot, a witness that compacted `m` away under a later write and a late joiner holding only a snapshot are all inside the space searched). Nodes that are left always read alike. What differs is the run with compaction against the run without:

1. **`m` stands only because Carol compacted.** S4: Carol, removed and not knowing, takes in `m` and compacts. Alice receives the snapshot before hearing of Carol's removal and vouches for it, so `m` stands. Without compaction Carol's word is an addendum, written only once she hears of Mallory's removal; by then Alice knows Carol is removed, and nothing vouches for an addendum. The same happens with nobody removed but Mallory, if Carol's device dies after its snapshot got out and before its addendum did. Cause: a snapshot is given before hearing and can be vouched for; an addendum is given after and cannot. The two do not mean the same.
2. **`m` falls only because Carol compacted.** Mallory's honest `m` is at Carol. Dave removes Carol; she compacts and syncs with Dave, who has not heard of Mallory's removal. With `m` as a commit Dave takes it in and is its witness. Inside the removed Carol's snapshot he gets nothing he may trust, and `m` is refused everywhere.
3. **The remainder the claim allows** is real and wider than a lost device:
   - *Every device alive.* `a` is only at Erin, a reader. Mallory sends `m` to Erin, who drops `a`. `m` falls. `a` is gone; without compaction all read `a`. A removed Mallory can do this on purpose to any reader that has not heard.
   - *A device that synced before it died.* Carol held `a` and `m`, compacted, synced with Alice, died. Alice has `m`, refused, and never got `a`.
   - *A removed device that still has it.* Carol, removed and not knowing, compacts `a` into a snapshot nobody may trust.
4. **Removal among admins breaks it the other way.** Alice removes Mallory; Carol hears, refuses `m` and drops it. Dave, not having received that removal, removes Alice. The removal falls, Mallory is a writer again, and `m` is valid but gone, though a standing writer with a living device had received it. "A fallen removal revives nothing" cannot be a rule: no node can tell a removal that fell from one that never counted (argued). Role writes themselves still read alike, since none is dropped.

**Tess's test.** 1 and 2 fail it directly: whether Mallory's write counts turns on compaction. In 3 the removal works the same either way and what turns on compaction is whether Bob's `a` survives it.

**Giving word at intake** (a receipt on taking a write in, which falls with its writer) was run as a diagnosis, not a proposal: it closes the dead-device form of 1 (`two`, 8 steps); S4 still breaks (one schedule, by hand) and the remainder stays (`reader`). Its searches with Dave did not finish.

**What a removed party can do.** Alone: write through any standing writer that has not heard, for as long as one exists, and destroy a last copy at a reader that has not heard. With a removed friend: nothing more than each alone, once their removals are known; a friend whose removal a writer has not heard can pass anything on as its own. **Against Tess's rule this gives up S1**: a write made after the removal counts if it reaches a standing writer before that writer hears. The claimed time decides nothing, and a device away for a year leaves Mallory her window for a year.

## First receipt
**Rule.** A writer signs a receipt for each write of another party it takes in while holding no removal of its author. A write with such a receipt, or named by the removal, stands for good, whatever happens to its writer. Replaced data is dropped once the replacing write has one. Holds 3 (modelled).
- "Accepted" has to mean: by a party that can write, shown by its signature, final even if that party is removed later. Receipts by readers would let any reader put a removed writer's work in.
- **A removed party**: as above in S1, and with one more removed party to sign (S5) it never ends. Alice can still revert by hand what she sees.
- **An honest offline writer** loses only what no other writer received before hearing. **Storage** is freed once a second writer has the write.
- **Goes**: content lists, addenda and their window, snapshots that turn invalid, the own cover. **Comes**: a receipt per write; readers wait for one before dropping.

## Hold
A write is *settled* once every device that could sign a removal reaching it has signed for it; replaced data goes only under a settled write. Holds 3 under the remover's list alone, Tess's rule or "before hearing" (modelled); Tess's rule fits unchanged, since Carol in S1 dropped nothing under `m`. Its price is what Zero growth forbids: Alice's laptop off for a month keeps every old version on every node.

## Do grants and removals need the same answer?
Role writes alone can be rejudged for ever: none is dropped (read). No clean split follows, because content is judged from roles, so rejudging roles rejudges content unless a rule says where content stops listening. Only First receipt gives the split exactly: content never, roles for ever. Break 4 above is the split failing.

## Only Tess can answer
1. Is a removal that two removed parties together can ignore for ever (First receipt) acceptable?
2. If not, which part of 3 may give? The witness rule gives it in the four places above; no rule leaving only the remainder was found.
3. Is giving up S1 acceptable at all? Both rules left need it.

# Detail

## A. Arguments
Quiet: every live honest node has exchanged all it holds. A reading is a function of the commits held. The reference is the same run with no drop.

**A1 The drop rule.** If node n drops body x because write w replaces it, and some run extending n's view judges w invalid while x is valid, then in the run where n held the last copy of x the reference reads x and no node can. So 3 needs: n drops under w only if w is valid in every extension. The converse (reads equal the reference when every drop is under such a write) is argued for a last-write slot and modelled, not proved for merging types.

**A2 Who must sign.** Let X be able to sign a cut of w's path. Run 1: X signs nothing more. Run 2: X had signed a cut not naming w before w was written, and it has not arrived. n's view is the same unless it holds something X signed after receiving w. If the rule keeps w valid in run 2, it does so on the signatures in n's view, none of them X's. The author and those witnesses can produce the same commits in run 2 with all of them already removed (stamps and receipt claims are theirs to choose). So a rule that settles w without X lets its witnesses write after their removal. The number of witnesses is the only knob: none (a removal stops nothing new), one (First receipt), all cutters (Hold). A majority of admins sits between and needs an agreed count of admins, which is the fork problem again (guessed).

**A3 Refusals.** The same argument with valid and invalid swapped: a refused body may be dropped only if it is invalid in every extension, or a holder is sure to have it when it turns valid. An addendum meets the second (its writer holds what it vouches for, as long as body and addendum travel together). A re-grant does not.

**A4 Roles.** A role commit is never dropped, valid or not (spec/history.md §10), so a role reading at quiet is the reference's whatever the rule.

## B. The model
notes/studies/removal-reach-model.py (Python, no dependencies; `removal-reach-model.py <variant> --<shape>`). A slot with puts and a delete, last write wins. A removal lists what its writer had received from its target. Sync is whole and both ways. Mallory sends each write to whom she likes, always stamped before her removal. Carol may write once. `two`: Alice, Carol. `reader`: plus Erin. `witness`: plus Dave, who may remove Carol, and Carol, once removed, may sign for all Mallory has sent. `admins`: Dave may also remove Alice, and either may remove Carol; a removal falls with its writer's removal unless listed. Every schedule runs with and without its compactions; checked at every prefix: each node reads as in the run without, and nodes read alike.

| variant | survives a removal | replaced data goes | two (8 steps) | reader (6) | witness (6) | admins (6) |
|---|---|---|---|---|---|---|
| `today` | list, addenda by claimed time, a valid snapshot's copies | under a valid snapshot | fails | fails | fails | |
| `stands` | as today, snapshots never fall | same | fails | fails | fails | |
| `now-list`, `now-claim`, `now-heard` | list; + addenda by claimed time; + by hearing | under any valid write | fails | fails | fails | |
| `settled-list`, `-claim`, `-heard` (Hold) | same three | under a settled write | holds | holds | holds | |
| `settled-one` | as `-claim` | one admin's receipt | | | fails | |
| `taken` (First receipt) | list or any writer's receipt | under a write with one | holds | holds | holds | |
| `taken-rejudged` | receipts fall with their writer | same | holds | holds | fails | |
| `witness` | list, addenda and snapshots by hearing | under a write taken in itself | more, rest | more, rest | more, less, rest | more, less, rest |
| `witness-intake` | receipts at intake, falling with their writer | same | holds | rest | not finished; more in S4 by hand | not finished |

For the `witness` rows compaction may be a plain drop or a snapshot, and a difference is sorted: `more` (the compacted run shows a later write), `less` (it misses a write that a standing writer with a living device had received), `rest` (it misses a write no such writer had received: the claim's remainder). No run of them read unlike between nodes. States per run: about 100,000 to 2,300,000. `settled-claim` with re-grant reviving fails in five steps.

Shortest failures:
- `today`, `stands`: `a` at Alice; Alice removes Mallory; Mallory sends `m` to Carol; Carol compacts. Compacted `m`, never `a`.
- `now-*`: `a` at Carol; Mallory sends `m` to Carol; Alice removes Mallory; Carol compacts. `a` is gone.
- `settled-one`: `a` at Dave; Alice removes Mallory; Mallory sends `m` to Dave; Dave compacts under his own receipt.
- `taken-rejudged`: `a` and `m` at Carol; Alice removes Mallory; Dave removes Carol; Carol compacts.
- `witness` more: `a` at Alice; `m` to Carol; Alice removes Mallory; Carol snapshots; Alice and Carol sync; Carol's device dies. Or: Dave removes Carol; Carol snapshots.
- `witness` less: `a` at Alice; `m` to Carol; Alice removes Mallory; `m` to Alice; Dave removes Carol; Carol snapshots; Carol and Dave sync. And (admins): Alice removes Mallory; Alice and Carol sync; `m` to Carol; Dave removes Alice; Carol compacts.
- `witness` rest: `a` at Erin; `m` to Erin; Alice removes Mallory; Erin compacts.

**Limits.** One slot: no merging types, text or sets. No forks (nobody removes Dave), paths through holders, links, purge or expiry. One removal per target. Honest admins. A node remembers when it first received a commit after dropping it. Whole sync. Mallory does not send again after her removal falls. Bounds as in the table: a pass is "no failure this small".

## D. Other answers tried
- **A cancelled write leaves a hole** (it still replaces what it replaced, and shows nothing; the purge design's idea, issues/purge-history-expiry.md). Reads then never need the dropped data. But a refused write must then act on every node, so a removed Mallory can blank anything older than her removal for ever. With receipts added it is First receipt with a smaller prize.
- **A time bound** (a removal reaches back at most T). Fails the razor of vision/arbitrary-values.md: nodes disagree on when a removal arrived, and a device offline longer than T is either ignored or breaks it.
- **A snapshot says when its writer received each write** (issues/snapshot-keeps-late-removed-write.md). Fixes S1, not S4 or the `now-*` failures.
- **Only the author drops its own replaced writes.** The remover may have received the older one alone.

## E. Not studied
Merging types; purge and expiry; blind stores; forks and side changes; the witness rule with addenda that vouch for addenda, or with snapshots nobody may vouch for; what the engine would lose in lines.
