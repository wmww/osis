# Whose commit is it, once an actor's keys have changed
> Summary: A design that cannot be built as it stands: it lets when a commit came decide whether it counts, so nodes with the same commits may differ for good (Attacked, which also says what of it can be kept). New keys take hold on a thing as a revoke does, by a vouch of the actor's own that names what it keeps, its answer. Until that comes, what a node had goes on counting and nothing new by the old keys is taken. The rules, what goes of today's, stories, path keys, several authors, what was turned down, questions for Tess.

**Modelled** = run in core/test/whose-model: `hand` (stories), `search` (random plays), `ends` (who replaces keys). **Argued** or **guess** = not run.

F is an actor with a thing A behind it; T a thing F has a role on; S a succession of F.

## Principle
> **New keys are a revoke of the old ones: on each thing they take what the actor does not name.**

So there is one mechanism, not two. A revoke has a list: what its writer had received stands, the rest falls. A succession cannot carry one, as it may name no thing. The list is a role commit on T, written by F with its new keys: F's **answer** to S there.

## The rules
**Whose a commit is**
1. A commit by F **counts as F's** at a node where it **had** it and no answer ended that, or where a name for it stands.
2. **Had**: the node took it while it went by the keys that signed it, or as it first read T. This is kept with the commit. It is the only thing that arrival decides.
3. **An answer** is a vouch by F that states a succession S. It stands or falls as a lowering does, needs the role that what it ends needed, and is trusted as one in a fork. It ends, on T, what F signed with any keys but those of S and later ones, save what it names. Nobody answers for another actor.

**Names**
4. A list or a vouch **names** commits. A name speaks against every change of keys, and against each lowering dated before it. It counts where its writer's commit does and the writer had the role to do the like: admin for a role commit, write for the rest. What a lowering or an answer itself names it does not take.
5. **A role commit waits** until every role commit, purge request, path key and succession it names, and the succession of the keys that signed it, is held. Waiting, it counts for nothing and was not received. Of a text only the name is needed.

**What a node writes**
6. On hearing of S, each node behind F that holds the new keys answers on T, where F has a role there and no answer to S stands, also where it has nothing to name. Who makes S does so at once.
7. It names what it reads as counting and had **in time**: before it heard of the change, and by the change's date. Also, whenever it came, what somebody still in wrote, as the actor path tells those behind F. It names none of F's own earlier vouches, but again what they kept.
8. Anybody else who may vouches for what has then fallen and it had in time; and for that before it seals a key by it. By what it may not vouch for, signed with replaced keys and unnamed, it seals none.

**Keys**
9. Of F's ends a node **outside** goes by what it had first, by all that came at once. Several ends are reported as a fork of keys.
10. **Behind F** it goes by every end made by somebody who is in by its own reading, but another side's: one sealed to somebody out here although who made it had heard of that revoke. A succession tells those behind F which revokes that one had heard of.
11. It replaces, naming them all in one succession, the ends whose keys it holds of which one is sealed to somebody out, or made by somebody out and not yet replaced. Another side's it leaves. Several good ends are joined by who made the latest.

A control fails for each of 1 to 7 and 9 to 11, but for the last sentence of 7 (argued). 8 is argued.

## Why it holds
- **A revoke stands through a change of its author's keys.** Nothing F did is gone between S and F's answer. Hiding it until then is what gives a revoked admin its role back (Turned down).
- **One who is out adds nothing where S was heard**: by the old keys nothing more is taken. Where S was not heard, what it sends counts until F's answer, as with any revoke not yet heard of. If it uses the gap to revoke F, that is a fork of two admins, and shown.
- **No date decides what counts.** The date of S is read only by who writes names, as vision/permissions.md says. So nobody takes anything by dating a succession back. An answer dated back by one who was admin is a lowering dated back: who had T stays where it was, who comes new is asked (modelled).
- **Nothing counts for ever at one node alone.** What only Rita had falls with F's answer. Before it, nobody seals by it (8). Nodes differ for good only where nobody behind F ever opens T again.
- **What is trusted**: takings alone, as today, an answer among them. That a commit is F's is never trusted, and an act that fell and comes back needs its reasons anew. So the proof of notes/studies/what-stands.md stands as it is. Trusting whatever stood would keep a commit that a hostile admin had vouched for, after that admin is out (modelled).

## The questions
**1. Named ahead.** Mallory signs a grant as F and shows nobody, vouches for it by name, is revoked, then shows it. By rule 5 her vouch waits for the grant, so the revoker never had that vouch and does not name it. When both come they fall. This holds however many vouches lie between, as each name is either held or waited for.
- **Waiting for ever** harms only its writer: an honest commit names only what its writer held, and who hands it on holds that too. Role commits and purge requests are never dropped, so none is lost to compaction. What waits is bounded as parked commits are.
- Left: one plain text whose name somebody let out while still in (bearable, Tess). A vouch naming it stands once a list names that vouch.
- Simpler, tried: no name outlives who gave it. Then a founder's grants, kept by the list of who revoked the founder, would have to be named again by somebody whose own role rests on them (modelled: it never rests).

**2. An honest end left open.** Ann revokes Mallory, and Ben, not having heard, had just replaced F's keys and sealed them to her. She makes up a fork on A. Ann goes by Ben's end, as he is in, and replaces it, whatever Mallory made up, as Ann asks her own reading alone.
- **Out on every side**: Alice and Eve revoked each other. Alice let Dave in, and he replaced F's keys; then Alice, or Frank, revokes Dave. Whoever is in and holds the keys of Dave's end replaces it. An outsider who had it first goes on to the new one.
- **No rule asks what may be on some side.** Each side replaces what its own reading says.
- **Left**: an end that Dave sealed to himself alone. That is a fork any revoked admin can make; an outsider who had it first stays until its user chooses.

**3. Who, when, and rest.** Who revokes, at once; else whoever behind F first finds it due after a complete pass. It rests as each side replaces an end at most once: what one side makes, knowing of the other's revoke, the other leaves (modelled: 20,000 runs; where each replaces the other's too, two in five never rest). Left as today and not modelled anew: seals between actors behind each other (spec/actors.md §7, Left out).

**4. Path keys.**
- A **certificate** on T, under T's data key, holds the path key, its author F, F's signature, and the actor path from the writer up to F, each step sealed under the data key of the thing it passes. A content commit carries one signature, the path key's. Role commits, successions, and stamps at blind stores carry the whole path themselves.
- **A certificate is F's as any commit is**, and a content commit by rule 1 goes by its certificate: had, or named.
- **What an answer names**: the whole path key of somebody still in; single commits of who is out. A path key so named may go on signing. Only F can name one whole, as only those behind F can open the path. Olga, another writer of T, names single commits.
- **It must not last**: named whole, a key signs without end. So by rule 7 no later answer names an earlier one, but names again. So that this stays small, single commits of who is out go in a vouch of their own, which a later answer names as one (argued). Rule 7 is then: no vouch that names a path key is ever named.
- **Who learns what**: readers of T see which of F's path keys went on and which ended, so that one of those behind F is out, and which texts were theirs. Those behind F see who, one step in. Blind stores see no certificates.
- **Today's inner author goes**: the path in the certificate says it once. "Who wrote it is in" is asked of the path.

**5. Several authors.** A header lists its authors, each a certificate or an actor path; each part says which by its place in the list, left out where there is one. Every author signs the whole header. Each part is judged by its author alone, on its thing; a name speaks for a commit's parts on the thing it is on. An answer of F's ends F's parts and no other's. A node checks the signatures of the authors on things it holds. Role commits keep one author and one thing. (Argued.)

**6. Hidden role commits at a new node.** No pending state of their own is needed. Who first reads T takes all it is given as had, and F's answer among it ends what is F's no more. Without the answer it may read something made up; but a peer that holds back the answer could as well hold back any revoke. A node is still asked where T has an open fork.
- A founder who left long ago and whose keys changed since asks nobody anything (modelled). By today's rules a newcomer is asked in a case much like it (roles-model `a_revoked_founder_does_not_end_the_question`).

**Date takings** go: a succession takes by its answer, never by its date.
**Purge requests** are role commits to rule 5, as one held back destroys when it comes out, and need write, as the purge does, to be spoken for. With admin asked of them, a purge request that F's people had differs between nodes where F only writes T (modelled).
**Write and read successions** (argued; the model has one level): an answer to a write succession ends what the replaced write keys signed, not what F's admin key did. A read one replaces no key that signs, and needs no answer.

## Snapshots
- **A name for a snapshot says that the snapshot is its author's and came in time. It says nothing of the writes in it.** So it does not mend a revoked writer's late write carried there (notes/studies/snapshots.md; its second design does).
- **A snapshot by replaced keys** is content: it counts where had until F's answer, and then where named. So everybody's writes in it stay in view at who had it. With content hidden until vouched for they would all go.
- **It can still go for a while.** Ben, behind F, compacted a page that ten people wrote; Ann had not received that when she answered. The snapshot falls at every node, and with it what its readers have dropped, until Ben or any writer who had it vouches. A name for it may come later than one for the texts. Ann, who still holds the texts, names those of F; the other nine people's count by themselves where they are held.
- No own cover is needed, nor a list that speaks for what a snapshot carries: issues/snapshots-as-plain-content.md fits.

## The price for texts
Ann takes her lost phone out of her account, from a laptop that does not keep the family's photo thing. What do the others see of Ann's photos there?

| rule | what they see | cost |
|---|---|---|
| hidden until vouched for | all of Ann's photos vanish from every screen, and everybody's writes in a snapshot of hers, until a node of Ann's or another writer who had them is up. Where Ann alone writes, until hers is | none in rules, but it cannot hold for role commits, so content would need a rule of its own |
| **shown until Ann's own node has answered** (the design) | nothing changes for who had them. What the phone sent out late to somebody who had not heard shows there too, until Ann's answer | the same rule as for roles; nodes differ until the answer |
| shown for good where had | the phone's late photos stay with some for ever | nodes differ for good |

The second. Whole path keys make the answer small, and do not shorten the wait by themselves.

## What users notice
1. A change of keys hides nothing that people had. Who comes new is asked nothing, but where F's people replaced keys apart and have not joined them yet.
2. What a lost device sent just after it was put out may show at who had not heard, until the owner's node opens that thing. Today it goes as soon as the change of keys is heard of.
3. **Unaware**: Ben, as the account, revokes Mallory from T; Ann, not having heard, changes the account's keys and answers. Mallory is in again until Ben's or another admin's node vouches for his revoke, and can use that to make a fork. It is what happens where Ann revokes Ben in his own name (notes/studies/what-stands.md, What users lose). The model reads the two alike. So issues/simplify-successions.md, 7 is that known loss, not a fault of its own.

## What goes
**spec/actors.md**
- §3.2: 3 rules become rule 9 and 10, and that a rival stays out until the next batch goes. §2, §3.1: handing over, and putting out.
- §4.1: signing with a key of each end. §4.2: being asked set by set along each line, the date on both clocks, **What a date takes**. §4.3: what a hidden commit is.
- §5.2 to §5.4 whole: words against a succession, answers as an admin's too, hidden role commits that may matter. §5.5: when S surely takes nothing, the admin's vouch that names nothing.
- §6: the second signature on each commit.
- §8: Tended by what is sure, Handing over.

**spec/validity.md**
- §1.1, §1.3: a succession's taking, and its needs. §1.5: waiting on words for whose a commit is, and on a date's takings. §5.1: successions in the trust set beside their takings.
- §1.7: what each word is against; that a list's word falls with a later lowering that does not repeat it; the lesser demand for content; that lists name successions; own covers.
- §1.8: vouching for a succession. §5.4: pending for a hidden role commit.

**Code** (by what it does; not traced to functions): in osis-perm the judging of words against successions, date takings, answers by admins and hidden commits that matter; in osis-engine the writers of these. `View::aside`, `How::left` and most of `Off` in roles-model, which whose-model can replace once it has levels, may-grant and leaves.

**The count**, of numbered rules and bullets, with today's counted from the text and the new ones estimated from the rules above:

| | today | then |
|---|---|---|
| spec/actors.md §3 to §5: keys gone by, authored, words | 33 | 9 |
| §6 who wrote it | 6 | 3 |
| §8 replacing keys | 11 | 5 |
| spec/validity.md §1.5 loops | 14 | 11 |
| §1.7 words, §1.8 what a writer names | 26 | 15 |
| **together** | **90** | **43** |

spec/actors.md §7 (17, the seeds of an actor) stays but for a line.

## What was modelled
One thing; five actors, one with three people behind it; grants at write and admin, revokes, texts, purge requests, vouches, successions, apart and joined. Mallory is in under two names, acts, keeps things back and names them, is put out, then makes up anything at any date by the keys she had and by rivals of the new ones, and picks the order in which each node hears each commit.
- **Asked**: what is hers counts nowhere, and nobody's reading moves, but in a fork that is shown; all who heard all read alike; who comes new reads as they do; it comes to rest.
- **Found in 20,000 plays**: none. Of 14,464 where hers comes amid the news that she is out, 2,520 end in a fork of T or of F's keys, shown.
- **Controls, of 20,000 plays**: what was had says nothing (over 1,000 faults); an answer ends nothing (newcomers taken in, 4,511); what names the unseen does not wait (546); another admin answers (4); what stood is trusted (over 1,500); nothing is trusted (669 more forks at people who had read T). Of 1,200 plays: no answer where there is nothing to name (6), names for what came after the change's date (340). The answer by another admin is caught rarely, so a fault as rare may be left.
- **Keys** (`ends`): five people behind F, two sides or one, one person out on both. 20,000 runs rest, with no end left to one who is out everywhere that somebody in could replace. Each control fails: an end by one who is out only passed over (a third of the runs leave one open), another side's replaced too (two in five never rest), one made by who is in left alone (a third).

**Not modelled**: levels of keys and write successions; may-grant; leaves; path keys; several authors; snapshots; two actors behind each other; blind stores; rule 8's sealing. Forks made by people before Mallory is out are set aside, and so is a fork of keys with a rival of hers, as shown.

## Attacked
Stories: whose-model `tests/attack.rs`. Honest people long apart, some gone for good: `tests/apart.rs`. Each mend is a switch in `Mend`.

**The principle fails.** By rules 1 and 2 two nodes with the same commits read differently, outside any fork, until F answers, and for good where it never does. vision/abstract-model.md (Commit) asks that the same commits read alike in whatever order they came.

**These outlive "had"**, heaviest first:
1. **A name speaks against what its writer had not heard of** (rule 4). Ben puts Cat out of F, replaces F's keys and answers. Cat, by the old keys, makes D an admin of T, and shows only Ann, who has not heard. Ann's node replaces the keys too (Cat can bring that about, by leaving), and her answer names D's grant. Joined, D is an admin for good, and nothing is shown. Two revokes keep what both name; two answers keep what either does.
   - The search missed it, as nobody in it replaced keys that they found due by themselves. Once they do, 802 of 14,464 plays go wrong.
   - Mend: a name says which changes of keys and which lowerings it is against, as spec/actors.md §5.1 has it, and a later answer repeats a name only if it, or its writer, can speak against each change. With that, and 4 below: 6 of 14,465, and 16 of 20,000 elsewhere. Of those looked at, each had an admin who revoked F without having heard of its new keys: that takes F's answer away, and F has no role to give another. No mend seen, but that the admin revokes again.
2. **Two honest answers end each other** (rule 3). Ann and Ben replace F's keys apart. Until somebody joins that, whoever hears both at once has an open fork on T; and only who made the latest may join (rule 11), who may be gone for good. Work signed by one end is nothing where the other came first. Mend: sign with a key of each end held (spec/actors.md §4.1, which What goes drops). Of 2,000 runs with Ann gone, forks go from 66 to 15.
3. **The level of the key is lost** (rules 3, 4). Who has only write behind F names, by F's write key, a grant made up by F's old admin key, and it stands. Mend, for this and 5: a name needs the role **and the key** that doing the same oneself would.
4. **Who else may speak waits until something has fallen** (rule 8). So where F's people are away, who comes back is never told what F did before, though an admin who knows is there. Mend: speak at once, as spec/actors.md §5.5 has it.
5. **May-grant** (rule 4). F may grant without being an admin, so its answer cannot name its own grants. With everybody honest and online, 15 of 2,000 runs stay apart for good; with the mend of 3, none.
6. **Leaves.** Who has left cannot answer, so the next change of F's keys undoes the leave at who had not heard of it. If Ann leaves as F while Ben answers apart, one node shows a fork and another has F still in. Mend: an admin closes every leave, as spec/permissions.md §2.5 does for may-grant. None seen where F was the only admin. And an answer must be able to end a leave with any role, or a made-up leave puts out a reader for good.
7. **Keys at second hand** (rule 8). D, let in by a made-up grant of F's, lets M in by its own good key; M is sealed T's key, though D is not. So is whoever a rival of F's keys lets in, as its keys are an end and not replaced. Mend: seal to nobody whose role hangs on a commit that is not sure to be its author's. The same should hold for purges and all else that cannot be taken back.
8. **A closed actor** (argued). A closing succession gives no keys, so nobody can answer it, and what was made up by F's old keys is never ended. An actor should leave its things before it closes.

**Hold, argued only**
- **Rule 5**: names cannot go round, as they are hashes, and what never comes harms its writer alone. But every check by which one node may refuse a role commit that another took now also turns off a revoke that names it.
- **Two hostile together** (rules 10, 11): Cat, still in, seals an end to Mallory and says she had heard that Mallory is out. It is then left alone as another side's. That gives no more than handing over the keys, and ends once Cat is out, if somebody in holds them. "That revoke" must mean the one by which Mallory is out now: after a revoke, a grant and a revoke again, the first must not do.
- **A write succession beside a rival admin one** goes with the set it is of. A text that Cat wrote by the old write key stands if Ann had it, as today.
- **Several actors deep**: whether F's end is good turns on who is in behind it, which may turn on F's own commits. spec/actors.md §3.2 stops that within one batch, and What goes drops it. Keep it until a model shows that it is not needed.

**Falls with "had"**
- Whether an older commit counts where it comes after the new keys: a node that comes back hears of the keys first. So everybody may hold Ben's honest revoke, signed before he heard, and go on sealing keys to who is revoked, until somebody behind F names it.
- What a node had that was restored, let in again, or dropped a body (spec/validity.md §2.4 counts that as never received, and rule 7 needs it). First reading takes everything, coming back nearly nothing.
- Who comes new takes all that the old keys make up, until F answers.

**The count of 43** leaves out what 1 to 4 and 8 bring back, that a commit passes at each end, and the stop within a batch: about 50 (guess).

**Not tried**: a model of two actors behind each other, and of two hostile parties; levels, leaves and may-grant beside somebody who lies, in random plays; read successions; whether a node in truth hears of keys first, against the code.

## Turned down
| rule | smallest counterexample |
|---|---|
| Hidden until vouched for, role commits too (vision read literally) | Mallory minted T and let F in; F revoked her; Rita has that. F's keys change, and Rita hears so before the vouch. The revoke is hidden, Mallory is admin and revokes F. The vouch rests on F's role and comes too late: Rita stays on her side, unshown (modelled). Note: this fails because Rita silently trusted Mallory's revoke during the unanswered gap, not because every non-`had` rule is impossible (making unanswered conflicting role commits pend/fork instead was not modelled here) |
| What stood in the last reading is its author's | Mallory, an admin, vouches for a grant made up by F's old keys, and is revoked. It stays (modelled) |
| A succession is held back at a node until its answer on T comes | the lost phone goes on writing as F until Ann's node opens T, and Mallory, who passes on the succession alone, drags that out. Held back is only what it takes of the past: rule 1 |
| Another admin answers for F | Mallory's rival of F's keys reaches Olga first. Olga answers by it, and F's honest line falls at every node (modelled) |
| F answers only where it has something to name | a newcomer shown a grant made up by the old keys takes it (modelled) |
| An end by one who is out is passed over | Dave's, above (modelled) |

## For Tess
1. **When a commit came goes on counting, until its actor has answered.** vision/permissions.md has arrival decide only who may vouch. Read literally, a revoked admin comes back (Turned down, first row). May vision say: what a node had from an actor before its keys changed stands until that actor says what it keeps?
2. **Only somebody behind F can say what F keeps.** If nobody of theirs opens T again, what the lost phone sent out late stays with who had it, and newcomers may be shown more. An admin of T can revoke F. Is that bearable?
3. **The price for texts**: as the table has it, the middle row?
