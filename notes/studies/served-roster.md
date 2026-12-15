# The served roster
> Summary: Study, not a design: serving a roster by what the roster says instead of by a secret it controls: what it removes, gives up and leaves open, the other designs, what was modelled.

## Answer
Yes, one design looks clearly better: **let the roster itself decide who is served it**, instead of locking it with a secret the roster controls. I call it the *served roster*. It has passed small models; nothing is built. It rests on a trade that is yours to accept (see What it gives up).

It fits your requirement: a first read needs no peer beyond the one that supplied the thing, and reading works offline.

It makes the forget-and-be-served-again loop **easier, not gone**. Your view that the never-held trouble comes from roster storage is about half right:

| Trouble | Would a better roster fix it? |
|---|---|
| A node needs a secret to learn whether it may hold that secret | Yes |
| A removed node forgets a thing and is served it again | Mostly: three smaller cases stay |
| A removed party sees later roster changes | Mostly, at honest nodes |
| Complicated sync opens | Largely |
| Readers shown rosters of other things | No |
| What a blind store learns | Mostly no: one of five leaks should go |

## The circle today
Bob's laptop wants to know whether Bob may read a note. The note's role entries say so, but they are locked with a secret that changes at every removal. If Bob was removed while the laptop was away, it holds an old secret. So today's design has many ways to hand a node just enough of the past: claims, outdated opens, certificate epochs, readable excerpts, stubs served for good.

## The served roster
1. Each thing has one **roster key** that never changes and opens all its role entries. An unshared thing derives it from its mint admin's, at no cost.
2. A node asking for a thing proves which holder it acts for, with a key only that holder's members have.
3. The node asked looks in its own copy of the roster:
   - **The holder has a role:** it serves the whole roster, and the content that role allows.
   - **The role ended, and the asker still holds the thing:** it serves the write that ended the role, with what is needed to judge it.
   - **Otherwise:** it refuses, as for a thing it does not have.

Boxes stay sealed to their holders, and content keys still rotate at every removal. Blind stores can answer too: they already read the rosters of what they keep.

notes/stubs.md rejects something close ("entry by role") because it needed a reader online and a roster at the node that judges. Blind stores could not open rosters then. They can now, so that reason no longer holds.

## Reading and forgetting
Both are open questions, and the served roster works with either answer to the first:
- **Read at once** (fits your requirement): a node reads on what it holds, stops when it holds the removal, and waits for its source's full answer only before *forgetting*. This passes the model. A node may briefly read old content if its role ended and nobody has told it.
- **Wait for one full answer before the first read:** also passes. I see no reason strong enough to choose it.

What each design makes of the loop:

| Design | The loop |
|---|---|
| Today's storage | Same. It needs several rules together. The other study's version, reading at once, passes a model of one thing and one holder |
| **Served roster** | **Easier.** A node that forgot is refused, like one that never had the thing. Three cases remain (below) |
| Roster open to anyone who can name the thing, or key carried in references | Gone for the roster, only because everyone may hold it. Content is as today |
| Separate roster key, served as today | Same |
| Each party gets only what concerns it | Easier, but the design fails for other reasons |

The three cases left with the served roster:
- **A peer that has not heard of the removal** lets the node in again. So a node tells the peers it is connected to before it forgets.
- **A fork.** Bob takes Alice's side, where he is removed; Carol's side still offers him the thing. He must remember which side he took, or he loops.
- **A hostile peer** can keep offering old data. This needs a limit per connection; I have not modelled one.

## What people would notice
- **Alice grants Bob a note.** His laptop gets in through any node that has the grant, a blind store included, and reads at once.
- **Alice removes Bob while his laptop is off.** It keeps reading what it has. Once it meets a node that knows, it is told and forgets the note, however many rotations it missed.
- **Bob's new phone joins after the removal.** A node that knows of the removal refuses it.
- **A rotation leaves Bob out by mistake.** He keeps what he could read and waits only for new content.

## What it gives up
- **After a removal, only honest nodes keep the later roster from Bob, not encryption.** He keeps the roster key for good. Someone who hands him later role entries shows him who was added, never new content. Anyone able to do that can already read the roster and could simply tell him. But a bug in our serving code would no longer have encryption behind it.
- **That has a small gap even among honest nodes.** If an admin hears only part of the news about Bob's removal, a grant it makes next can reach Bob through a node that has not heard.
- **A blind store sees which holder each visitor acts for**, where today it sees an opaque key. It already sees the roster.
- **Two nodes can be stuck until they meet a third**: two holders, each removed and then granted again by different admins, who meet only each other and each know only of the other's removal.

## What it removes and adds
**Removes:** claims and step keys (about 4.9 KB per grant to a reader, 2.4 to 4.9 KB per reader on each rotation); outdated opens and proofs per epoch; certificate epochs and readable excerpts; stubs served to everyone who ever had a role. From the never-held plan: opening with borrowed secrets, "every entry must open", and serving stubs entry by entry.

**Adds:** the roster key; a public proving key in each holder's keyset and each removal; showing your own grant to a node that has not heard of it; telling connected peers before forgetting; remembering your side of a fork; and each role write naming the role writes its author could pass on, so nobody passes one on without them.

**Leaves alone:** boxes, rotations, history, forks, kept units, evidence copies.

## What a better roster would not fix
- **Not knowing about a removal.** An offline node reads on, and a writer who has not heard still seals where the removed party can read. No design avoids this.
- **Forks**, and rings of removals that show no fork.
- **Readers shown rosters of other things.** This comes from the copies that prove a write was allowed.
- **Blind stores** seeing which kept things share blobs, what else a role commit wrote, which things a node asks for, and who keeps what.
- **Late writes and deletes**: a snapshot keeping a removed party's late write, or a delete undone because its author was removed.
- **Mutual holders** reading only one way.
- **Secrets from invalid boxes**, and the size of rotations in big groups.
- **The untraced test failures** on `never-held-2`. Some may go with the code they test; I cannot say which.

## Other designs
- **Open to anyone who can name the thing:** simplest, but rosters name accounts and teams, so one reference lets a stranger walk everyone's contacts. Already rejected; the reason stands.
- **Key carried in references:** linking to a private note would show its members.
- **Separate roster key, served as today:** a node that missed a rotation is never given its removal. Already modelled and rejected; that stands.
- **Each party gets only what concerns it:** impossible for writers, who box everybody, and for blind stores, which must judge.

## What was checked
- **One source, up to 4 role writes after the minting:** both ways of reading pass. That the node settles was checked at 3 writes.
- **Four nodes with partial rosters, 4 role writes:** passes in three network shapes, and with an admin removed, a fork, and a removed node that refuses to forget (there the loop was not checked). Two weak spots turned up: the stuck pair and the small gap above.
- **Broken variants** were all caught, among them: an ended holder told nothing; the roster served to anyone with its key; a node forgetting without telling its peers.

Not covered: the wire, content keys with several sources, teams inside teams, links, the public and cost.

## Questions for you
1. May the *later roster* be kept from a removed party by honest nodes alone, not by encryption? If not, the served roster is out.
2. May a blind store see which holder each visitor acts for?
3. Is the two-node stuck case acceptable?

If 1 and 2 are yes, I suggest pausing `never-held-2`, since much of what it adds would be deleted. The next step is a model with teams inside teams, before any spec.

# Detail

Read from the repo at 914afd08b5. Column A is today's storage with the never-held rule (notes/never-held.md), which is modelled and partly built; that rule is an open question, not a given, and E-read (the joint-properties study: read at once, wait only before forgetting) is its alternative. Marks: **[M]** model-checked here, **[S]** read in spec or notes, **[A]** argued, not checked.

## 1. Who needs what from a roster, and when

| Party | Really needs | Only because of today's mechanism |
|---|---|---|
| New grantee | That its grant stands now; its boxes; the holders' keys (to judge and, if it may, rotate); the current epochs | A claim to open the commit boxing it; step keys; a Head answer to compute the claim key |
| Reader | Who may write (to judge bodies), the holders' keys (to re-seal), each change of its own role. The promise lets it see the whole roster | Every sync epoch's roles secret, to open old entries |
| Writer | The whole roster with holders' keysets: it rotates, so it boxes everybody | Same |
| Admin | As a writer, plus the history of each grant it lowers (frontiers) | Same |
| Reader through holder H | H's role on T, and its own role on H; the end of either | A stub of T covered for good because H once held a role |
| Blind store of T | Who is let in, whose stamps and deletes count, its own role | Opening every role commit's whole header; stubs of every holder, upward |
| Removed party | The one write that ended its role, with what judges it, and only if it still holds something of T | The rotation superseding its epoch, evidence under its old certificate epoch, whatever else lies under that epoch |
| Joiner by link | As a grantee; its holder is the link's thing | Same as a grantee |
| Node offline for long | One of: "you still hold it, here is everything", "it ended, here is why" | Each missed rotation, in order, each under the epoch before it |
| Both sides of a fork | Both lowerings with their evidence, and each side's later writes for those on it | The lowerings under an epoch both sides hold |
| Reader of another thing N, written along a path through T | The grant writes on that path, not T's roster | Copies wrapped by certificate epoch |

Two needs remain in any design:
- **Absence is heard, not proved.** Whether a removal exists is learned only by hearing a source out. So a node that reads without hearing a source out may read on an ended role. That is allowed (an offline node cannot know), so no first read has to wait. Forgetting is different: judged on half an answer, it can drop what the node may hold.
- **Others must judge.** Writers rotate, stores judge stamps, and readers of N judge paths. So per-party delivery can hide readers from readers at most.

## 2. The design
Names are provisional.

- **Roster key** of T: random, or derived one way from the mint admin's while T is shared with nobody outside it. Never rotated. Role parts, and the certificates that judge them, go under it. A node let in is given it on the connection.
- **Holder key** of H: a signing key derived from H's secret at sync and one at read, its public half in H's keyset. A peer proves "I act for H at sync/read" by signing the connection's challenge. The removal of H carries H's newest sync holder key known to the remover, so a node that has dropped H's key record can still check who is asking.
- **Enter**: a node holding nothing of T names T's address and proves holders. It is served if one of them has a role in the answerer's roster, and refused otherwise.
- **Check**: a node holding something of T does the same, and also gets the write that ended its holder's role with that write's evidence. The evidence counts only writes the ending's author could have seen (the fix already proposed in issues/cert-epoch-walks-per-change.md).
- **Show**: two nodes that both hold T's roster key, neither finding the other in its roster: each shows the grant it holds by.
- **Pass on**: a node judging its role ended tells the connected nodes it still believes to be holders, then forgets T whole.
- **Side kept**: a node that forgets T keeps which side of a fork it took, and comes in by no node of the other side. The side is the node's own decision, not data of T, but it is something a never-granted node would not have: a question for Removed is never held.
- **Closed service**: a role write is handed on only with every role write it names. Each role write names the role writes its author could itself hand on. (Naming one whose own basis is lost would hold the new write back for good; the model found this.) Today only a lowering carries a frontier, a different list.
- **Judging**: secrets follow the role the held entries give, gained or lost at once, offline included. Only forgetting T waits, for the end of the answering source's role entries. The waiting variant (take secrets only then too) also passes, and contradicts Tess's requirement on first reads without a strong reason.
- **Finding shared things**: one filter beacon per sharing point, from the roster key, in place of one per epoch and class.

With a fork, each side answers by its own reading. A blind store answers if any of its readings gives the role, as with heads today.

## 3. Designs judged on the same list

A = today plus the never-held rule; B = served roster; C = open to whoever can name the thing; D = key carried in references; E = separate roster key, served by epoch proofs as today (never rotated, or rotated at removals); F = each party only what concerns it.

| | A | **B** | C | D | E | F |
|---|---|---|---|---|---|---|
| Learns too much: removed party | Later role parts through sources behind, certificate epochs, excerpts | Only its ending, from honest sources; opens anything later it is handed | Everything, for good | Everything, for good | As A, or opens anything it is handed | Little |
| Learns too much: strangers | Nothing | Nothing | Roster, then every holder's roster | Anyone with the reference | Nothing | Nothing |
| Learns too much: blind store | Roster; opaque claim keys; timing of holders' rosters | Roster; which holder each peer acts for | Every holder's roster, transitively | As B or C | As A | Cannot judge |
| Removed party learns of it | Yes, by six rules together | Yes, in one answer [M] | Yes | Yes | **No** if it missed a rotation (NHC_roster) | Only if a sealed removal is written for it |
| Reads on an ended role it has not heard of | Never-held rule: no. E-read: briefly, old content only | Briefly, old content only [M]; not at all in the waiting variant [M] | As B | As B | As A | Yes, until told |
| First read waits | Never-held rule: one pass plus the exchange of proofs. E-read: no | No [M] | No | No | As A | No |
| Reads offline | Never-held rule: a first read, no. E-read: yes | Yes | Yes | Yes | As A | Yes |
| Forget and be served again | Same loop, stopped by several rules together (reach check, stopping proofs, per-entry stub service) | Easier: refused once it holds nothing. Left: a peer behind, the other side of a fork, a hostile peer | Gone for the roster, which anyone may hold | As C | Same | Easier |
| Forks | As built | Both ends reach both [M] | Same | Same | Same | Needs both sealed to each |
| Millions of things shared with nobody | Nothing each | Nothing each (derived key) | Nothing | A key per reference | Nothing | Nothing |
| m direct holders | Boxes and claims: O(m) per rotation to each of m | Boxes alone: same growth, about half the bytes or less | As B | As B | As A | As B, plus a message per holder per change |
| Connections | Proofs per epoch held (issues/opens-cost-per-epoch.md) | One beacon per thing, one signature per holder | None | One | Per epoch | Per holder |

Earlier verdicts in the notes, and whether the reason still stands:
- **C**, notes/certificates.md ("under a key derived from its tid"): stands.
- **E**, notes/never-held.md option (b): stands for opening only. That model changed what the key opens and not how a source serves. B changes the serving.
- **Serving by role and judging departed peers**, notes/stubs.md Rejected ("Entry by role"), 2026-11-26: needed a reader online and the roster at the judge. Commit e0a3498191 (2026-12-01) put role parts under the sync roles secret, so stores hold the roster. It was also to sit beside credentials; here it replaces them. No longer stands [A].
- **One step key per thing for good**, notes/stubs.md Rejected ("a removed reader poses as any holder"): stands for a shared secret. B's proof is a signature by the holder's own key, which a removed reader of T cannot make.
- **Notices**, notes/stubs.md Rejected (a holder gets in only by meeting a reader): does not apply, since stores answer too.
- **F**: a grant list kept with the holder and per-grant boxes are rejected in notes/stubs.md: stands. For readers alone it is issues/readers-see-readers.md.

notes/sync-unread.md still says a blind store learns no grants or rosters. The spec (spec/sync-store.md §2) says it learns the roster, so that note is out of date.

## 4. Models
Branch `roster-served-model`, worktree /home/ai/osis/.worktrees/wt1, files under core/test/tla/keys. Local commit, not pushed.

**NeverHeld.tla, rule "served"** (`run.sh neverserved`): one source with the whole roster; N reads through its own grant, a holder H, and the mint admin M; grants, removals, an overlooking rotation, a re-seal; N joins at any point. Properties are the existing ones (same secrets, entries and openings as a twin that never had more; no loop; and either `Bound`, no read on a role already ended, with the first read within one pass, or `Old`, a secret read is never of an epoch later than a role N's sources gave, with the first read within no pass), and `NoLater`: N holds no role write made after its role ended, but the ending.

| cfg | setting | result | distinct states |
|---|---|---|---|
| NS_eager4 | reads at once, waits only to forget; 3 writes after the minting, settled within 12 steps | pass | 1,691,940 |
| NS_eager | the same, 4 writes, settling not checked | pass | 11,158,076 |
| NS_served4 | waiting variant, 3 writes, 12 steps | pass | 791,646 |
| NS_served | waiting variant, 4 writes, settling not checked | pass | 5,388,483 |
| NSC_now_forget | reads at once and forgets at once | **fails** `Live` (does not settle in 12 steps) | 2,188,874 |
| NSC_none, NSC_eager_none | an ended holder is told nothing | **fail** `QSecrets` | 67,093; 202,570 |
| NSC_ask | an ended holder is told even when it holds nothing | **fails** `NoLoop` | 352,365 |
| NSC_key | whoever ever had the roster key is served everything | **fails** `NoLater` | 19,467 |
| NSC_now | waiting variant, judged at once | **fails** `Bound` | 8,916 |


**RosterServed.tla** (`run.sh rosterserved`): founders A and B (admins), P and N granted and removed by either. Each node holds its own part of the roster and links never change. Properties at rest: linked holders hold the same roster (`Converge`), a removed node with a linked node that knows holds nothing (`Learns`), a granted one gets in (`GetsIn`), both ends of a fork reach both admins (`ForkSeen`). Always: `NoLater`, `NoLoop` (a node comes in at most three times after the last write).

| cfg | setting (4 writes unless stated) | result | distinct states |
|---|---|---|---|
| RS_full | every pair linked | pass | 603,798 |
| RS_line | A-N-P-B | pass | 24,556 |
| RS_star | N linked to A, B, P; no other link | pass | 55,694 |
| RS_founder | every pair, one admin removed | pass | 1,341,858 |
| RS_fork | every pair, admins may remove each other | pass | 1,612,210 |
| RS_hostile | every pair, N never forgets; `NoLoop` left out | pass | 658,440 |
| RS_line_given | P and N granted at the start, 4 more writes | **fails** `Converge`: open finding | 25,549 |
| RSC_saw | RS_full, `NoLater` over all an author held | **fails**: open finding | 72,919 |
| RSC_nointro | no Show | **fails** `Converge` | 1,450 |
| RSC_nopass | no Pass on | **fails** `NoLoop` | 34,457 |
| RSC_causal | no closed service | **fails** `NoLater` | 104,883 |
| RSC_side | RS_fork, the side forgotten with T | **fails** `NoLoop` | 1,570,079 |
| RSC_key | roster key alone is enough | **fails** `NoLater` | 12,424 |
| RSC_silent | an ended holder told nothing | **fails** `Learns` | 9,480 |


What the models changed:
- **Closed service**: without it, B was told of N's end without having P's earlier end, and handed N's end to P, who was already removed.
- **Pass on**: without it, a removed N between one admin who knows and a node that does not is let in and told to leave without end.
- **Show**: without it, P granted by B and N granted by A, meeting only each other, share nothing.
- **Check only for a node holding something**: telling whoever asks makes a removed node fetch its ending, forget it and fetch it again.
- **What an author names**: naming everything it holds wedged: a write whose basis was lost with the nodes that forgot it was never handed on.
- **Side kept**: without it, P took A's side of a fork, was removed there, forgot, and was let in again by B, for as long as the fork stands. A test on branch never-held-2 that hangs, `a_node_removed_on_its_side_stays_there_through_the_other_partys_grant`, has a similar shape. I did not trace it.
- A node passing on its own end can tell another that was itself removed, if neither knows. `NoLater` exempts exactly this (`told`).

Found and not solved:
- **Both granted again** (RS_line_given): described in the report. Showing the new grant to a node you know as removed would fix it and would show the grant to a truly removed one. I did not check what today's design does here.
- **A gap in closed service** (RSC_saw): P is removed by A. B hears only of P's end, not the grant before it, so B cannot hand that end on. B then grants N. N, not told of P's end, serves P, and P sees N's grant although B knew P was removed. It lasts until those nodes get the missing writes. Every node here is honest, so this is a (rare) exception to "a removed party reads no later roster at honest nodes".
- **A hostile removed node that keeps serving**: while a removed P is connected to it, it can make P take the old roster and drop it again and again. `NoLoop` fails there and is left out of RS_hostile. A rule such as "ask a peer again only once its answer changed" would bound it; not modelled.

Not modelled: content keys with several sources; nested holders (a team inside a team) beyond H and M; lowering read to sync; a holder's own keyset being behind at the answerer; peers disconnecting; partial listings with several sources; links and the public; the wire; cost; hostile writers.

## 5. What goes, what comes, what stays

**Deleted from the spec** [A, from reading]:
- spec/sync-store.md §3: step key, claim key, claims, claim block, taking a claim; spec/wire.md §5 claim blocks and pages.
- spec/sync-opens.md §4-§6: sync and read proofs per epoch, claim keys, Asking Head for claims, HeadMoved, outdated service, superseding entries, service mark, served out; the stub class's "ever gave".
- spec/crypto.md §4: the exception wrapping a commit under the epoch it supersedes (for role parts), certificate epochs; spec/sync-judgement.md §2 readable excerpt and one record blob per certificate epoch.
- spec/keys.md §7 roles secrets of sync epochs; §15 From a claim, Undecided, and the sync secrets kept beyond the grants.
- If the never-held rule were built: its rules 1, 3 and 5. Rule 2 (take at the end of a pass) is not needed with reading at once. Rule 4 (forget whole) stays. Rule 6 becomes the one answer to an ended holder. Against E-read, rules 1, 3, 5 and 6 go likewise.

A rough measure of code touched, by word count on main and not a count of lines that would go: "claim" appears on about 850 lines in 87 source files, superseding entries on 96 in 23, step keys on 89 in 18.

**Issues closed or overtaken**: opens-cost-per-epoch, cert-epoch-walks-per-change (its cost and the leak to a removed holder; not the leak to a sync-only holder's readers), certificate-epoch-node-local, claim-encapsulation, claim-page-owner-overwritten, claimants-moved-while-away. In removed-holds-what-never-held-lacks: the first two cases; invalid boxes stay open.

**Roster privacy, the faces in issues/roster-shown-past-promise.md**:
- Closed at honest sources: a removed holder opening later grant writes; a departed party reading later role parts; holders of an old epoch opening later commits; a sharing point's peers learning a roster it left.
- Unchanged: a writer showing a roster that gives no role; a unit's readers learning its chains' holders; copies holding more than the excerpt. These come from evidence, which any design here needs because N's readers may not be served A's roster.

**Blind stores, the faces in issues/blind-store-learns-past-promise.md**:
- Should go: following holders' stubs upward, since a store is refused a roster it has no role on. A node that could read through a roster's holder must then ask for that holder as a wanted thing. Not designed.
- Unchanged: shared blobs across kept units, guessable addresses, role commit headers, the shown filter. issues/per-thing-headers.md is independent and still useful.

**Stays**: boxes, history boxes, rotations, names and established epochs, left-out records, carried lowerings, floors, derived epochs, stamps, deposits, kept units, evidence copies, the walk, forks.

## 6. Open design points
0. **A limit on a hostile peer** that keeps offering a thing to a node that forgot it.
1. **Holders outside the mint admin** need the mint admin's old rotation commits to judge writes made under derived epochs. Today they come by its stub. They would have to come as evidence.
2. **Which of a holder's keysets to prove with** when the answerer is behind on that holder.
3. **Hide-readers** hides from stores the very grants this design judges by. A hidden reader would be listed by a proving key alone, without a name.
4. **The public**: anyone may enter. After its removal, the notice should go only to a node showing the roster key, or strangers learn the thing was once public.
5. **Where sync secrets are still needed**: the deposit key, the sync key of the head, and a holder's own sync proof. A thing that is no actor might need none, which would drop a box per holder. Not studied.
6. **What a role write's list of newest known writes costs** on a thing with many concurrent admins.

## 7. If you prefer to keep today's design
Two pieces are useful alone: count only evidence the author could have seen in a certificate epoch (closes one leak and its growing cost), and read at once, waiting only before forgetting (modelled in the joint-properties study, not here).
