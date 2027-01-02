# Whose commit is it, once an actor's keys have changed
> Summary: A proposal that nothing is built on, for Tess's design pass: vouching as vision has it, and for what vision leaves open, a role commit by replaced keys that nobody has vouched for, a fork that is shown. Who is asked what, what somebody with old keys can do, what it covers of an earlier attack and what not, what a second attack found wrong (Attacked), how it compares with today's rules, what was turned down.

**Status: a proposal. Nothing is built on it.** What is wrong with it is under Attacked, at the end, and not mended above. What is open stays open below.

**Modelled** = run in `whose-model` (gone: `git show 1f9e88493d:core/test/whose-model`; what came of it: core/test/actor-model): `hand` (stories), `search` (somebody who lies), `apart` (honest people, some gone for good), `ends` (who replaces keys). **Argued** or **guess** = not run. Nothing is proved but where it says so.

F is an actor with a thing A behind it; T a thing F has a role on; S a succession of F. To **name** a commit is to vouch for it, in a vouch or a lowering's list.

## Principle
> **New keys are a revoke of the old ones whose list comes later. Until it has come, each role commit by the old keys is in question, and that is shown as the fork it is.**

What counts is a function of the commits held and, in a fork that is shown, of the node's side. When a commit came decides what a node vouches for (vision/permissions.md, Vouches) and which side it is on, and nothing else.

**Why a fork**: the same commits can be an honest revoke of Mallory by F, or one that whoever has F's old keys made up afterwards against an honest admin. No rule that reads the commits alone reads both rightly (proved: they are the same commits; found before, `git show 9513334515`, What cannot be had). If such a commit counts, old keys write on; if it falls, Mallory is back, and can revoke F before anybody vouches. So it is undecided, and osis has one way to treat what nothing signed decides (notes/forks.md).

## The rules
**Whose a commit is**
1. A commit is asked about each succession of its author that replaced keys which those that signed it are, or came of. It passes one by a name against that succession.
2. A text or a purge request that has no name against one **does not count**. Beside rival successions it counts where it is signed with a key of each end the node goes by.
3. A role commit that has none is **in question**: the succession takes it and it stands against that, a fork as any. Givings, takings and vouches alike.
4. **Sides**: who read it as its author's before the succession came goes on so. Who went by the succession first does not take it. Who is behind the author sees by the actor path who wrote it, and takes it where that one is in. Who has neither takes the side of who let it in: what the basis of each grant to it reaches stands, what the basis of none reaches does not. Only where those grants differ is its user asked.
5. **An answer** is a vouch, by F or by an admin of T, that states a succession S. It ends every role commit on T signed with keys older than those of S that it does not name. It rests on a role as a lowering does, but that a leave is none of F's own F says by its keys alone.

**Names**
6. A name is an act as any: it needs the role, and a key of the level, that it would take to do the like. It says what it is against: the lowerings and successions its writer held. Against a succession the author itself may name what is its own with no role on T, as that says only whose it is.
7. A role commit waits until the role commits, purge requests and successions that it names are held.

**What a node writes, unasked and at once**
8. F's nodes that hold the new keys, and each admin of T, answer where no answer stands, also with nothing to name.
9. It names what it had in time, by the change's date and its coming; and, behind F, what somebody still in wrote. The date of a succession says nothing where its author had no role on T as it came.
10. It signs with a key of each end of its actor's keys that it holds.

**Which keys**
11. Outside, a node goes by the ends it had first, and by all that came at once. Several are a fork of keys, and shown.
12. Behind F it goes by every end made by somebody who is in by its own reading, but another side's: one sealed to somebody out here although who made it had heard of the revoke by which that one is out now.
13. It replaces, in one succession that names them all, those it holds the keys of that are sealed to somebody out, or made by somebody out and replaced by nobody in. Who made the latest joins several. Who revokes does so at once, others after a complete pass.

## Who is asked what
**Ann loses her phone. She replaces F's keys on a laptop that does not keep T**, where F had let people in and revoked one.
- **Who had T**: nothing changes on T but that F's texts are out of view until named. No question, and nothing pending. The fork is in the list of those its side settled (spec/validity.md §5.2): listed, not told.
- **Who comes new**: goes by who let it in. Not asked, but where two grants to it differ over a commit in question.
- **Who was away** and gets everything at once: as who comes new, by the grants to it. What F signed after these and nobody has named is not taken: a revoke among it does not hold at that node until it is named.
- **Until when**: until one node that keeps T, of F's or of any other admin of T, has heard of the keys. It answers unasked, and the fork is over at every node: all that it had is named, all that the old keys signed besides is ended.
- **Who can end it with no user**: F's people always. Another admin only where its role does not rest on F alone: no answer can hold up its own ground.
- **If none of these comes back**, each node stays on its side for good, unasked. What nobody had in time stays a listed fork.

**Modelled**, honest people with everybody there: 1,000 plays, in which the only ones asked were those of five where two admins had revoked each other, a fork as today. With all of F's people gone for good a newcomer was asked in up to 3 of 300. In the one play looked at Ann and Ben had replaced the keys apart, and nobody was left to join that.

**The departed founder.** Mallory minted T, let F in, left or was revoked, and has changed her keys since. All roles rest on her grant of F.
- **It is a fact, not a rule of ours**, that the commits do not tell. Made up: whoever has her old keys signs that grant of F afterwards, and F revokes her, naming it. The same commits; but there Mallory is the honest admin.
- **Naming without a role** (rule 6) would help if she spoke. She no longer keeps T, so does not know what to name. A list of it kept behind her actor would tell A's members where she acts, which vision/permissions.md (Grants) excludes, or, as bare IDs, let an insider put a grant on it that nobody has seen.
- **Made not to rest on her keys**: whoever restates her grants rests on them.
- **So rule 4 settles it**: who comes new goes by who let it in, unasked and for good (modelled). What gives: a newcomer trusts its inviter for what stood on T before. It does so already, as the first to show it T.

## What it gives up: who has an old admin key
What such a one (a lost phone, a revoked admin of A) can do, beside today's rules (spec/actors.md §3.3, §5.4):

| where | by these rules | today |
|---|---|---|
| a node that it reaches before S does | what it signs counts there until somebody answers | until S comes: S takes by its date what came after that. So **more** |
| a node that had S first | nothing, but an entry in the list of forks | nothing |
| who comes new | asked, if that one grants it a role too | T is pending while a hidden role commit matters, until an admin answers |
| by a rival of S | a fork of F's keys; a newcomer is asked if let in by both | the same; where an admin has answered, a newcomer is not asked, and goes by that admin's side unshown |

**The first row is the price**, and a question for Tess. At a node that had not heard, the lost phone lets a friend in; that friend reads what that node's side writes, as on any side of a fork, until F's people or another admin open T, or the node's user chooses. Going by the date instead lets whoever once was an admin take all it gave by dating its own succession back: the choice that the branch met before (`git show 9513334515`, What cannot be had).

## Why each rule holds
- **Same commits, same side, same reading**: by construction, as the reading takes nothing else. The model asserts more after every step: where no fork is shown, a node reads as one with no side that holds the same. With what was had counted and not shown (control `local`) the check fails at once.
- **Trust** in whose a commit is holds only while it is in question, and gives nothing else: whether the act stands is judged as ever. So notes/studies/what-stands.md applies with each node's sides as given (argued). A name gives no side: who read a commit by a voucher's word alone drops it with the voucher.
- **3 alike for givings**: F let Olga in, and Olga revoked Mallory. If F's giving fell, so would that revoke (modelled).
- **5 older keys only**: an admin whom a rival of F's keys reached first answers that; it must not end what F's people sign by the honest ones. Two honest answers made apart do not touch each other's line for the same reason (modelled).
- **6 what it is against**: Ben puts Cat out of F. Cat lets D in by the old keys at Ann, who has not heard, and Ann's answer names that. It says nothing against Ben's succession, so D falls (modelled). The level: who has only write behind F names nothing that takes F's admin key (modelled). A grant by may-grant is named by who may grant (modelled).
- **7** closes what is named ahead: a vouch for a grant that nobody was shown is not received until the grant is, so no revoker keeps it. Waiting for ever harms only its writer: an honest commit names only what its writer held, and hands on with it.
- **9 its last part**: who left may date her own succession before all she did, and then nobody could vouch for any of it. Going by receipt there is safe, as she has no role to make things up by (argued).
- **12, 13** rest as each side replaces an end at most once, and no end stays that one out on every side made or opens, if somebody in holds its keys (modelled, each with a control).
- **Only runs, or less**: 10 is shown by one story; that 8 should not wait until something has fallen is argued.

## The findings of the attack
An earlier form of this, in which what a node had counted until an answer, was attacked (this note as of 1bd433a115). Its stories are in the model.

| finding | now |
|---|---|
| same commits read otherwise, unshown | covered: the reading takes the commits and the side alone |
| a name speaks against what its writer had not heard of | covered by 6 |
| two honest answers end each other | covered by 5; work after it needs 10 |
| the level of the key is lost; may-grant | covered by 6 |
| who else may speak waits until something has fallen | covered by 8 |
| a closed actor cannot answer | covered where T has another admin (5) |
| leaves undone by the next change of keys | **in part**: shown, and mended by an admin's name. Where F was the only admin nobody can |
| keys sealed at second hand | **outside**: D, let in by a made-up grant, lets M in, and a node on that side seals to both, as on any side of a fork |
| rivals behind an actor left out twice in one batch | **outside**: not modelled; spec/actors.md §3.2 has a stop for it, to be kept |

**Two clauses follow from no principle here**: that F denies a leave by its keys alone (5), without which a made-up leave puts a reader out for good; and signing with each end (10).

## What stays wrong
- **An answer by one who had not heard** of a revoke by F ends it, as a revoke of an admin by one unaware ends theirs (notes/studies/what-stands.md, What users lose). An admin that had it vouches for it. Where an admin of T answers as F's people are gone, a revoke of F's that only a writer had is lost so.
- **Leaves**: where F was the only admin, nobody names its leave, and who heard of later keys first still has F in, as a listed fork.
- **Texts**: out of view at every node from when S comes until they are named. A snapshot by the old keys takes everybody's writes in it along, where their own commits are dropped (notes/studies/snapshots.md). A name for a snapshot says only whose it is and that it came in time, nothing of the writes in it, and can come later than one for the texts, where who answers first did not have it.

## Path keys and several authors
notes/studies/path-keys.md settles both, and it fits: what a path key signs counts as signed with the keys that signed its certificate, and F certifies again under its new keys what it would name. So rules 1 to 10 say nothing of path keys. Each part of a commit by several authors is asked about its own author's keys.

## Against today's rules
**This is today's design with its rule on arrival put right**, not another one: each step that made it sound brought back a rule of today's. Kept: names and what they are against, answers as takings, asking at each succession, a key of each end, forks of keys, loops and trust. So if it is built, I would edit osis-perm and its spec and not rebuild them: less work and less risk, as the tests of what is kept go on guarding it (judgment). What differs:
- **Goes** in spec/actors.md: in time as a reason to count, and **What a date takes** (§4.2); hidden role commits that may matter, and their pending (§5.4); handing over and putting out (§2, §3.1, §8); what is due but not surely (§8, Tended); the second signature on each commit, for the certificate (§6).
- **Goes** in spec/validity.md: a succession's taking by its date (§1.1, §1.3, §1.5); lists that name successions, that a list's word falls with a later lowering which does not repeat it, the lesser demand for content, own covers (§1.7); pending for a hidden role commit (§5.4).
- **New**: 3 and 4, the waiting of 7 for what is named (the basis waits already, spec/commits.md §2), and when an end is another side's (12).

| numbered rules and bullets | today | then (estimate) |
|---|---|---|
| spec/actors.md §3 to §5 | 33 | 15 |
| §6 who wrote it | 6 | 3 |
| §8 replacing keys | 11 | 6 |
| spec/validity.md §1.5 loops | 14 | 12 |
| §1.7 words, §1.8 what a writer names | 26 | 18 |
| **together** | **90** | **54** |

## What was modelled
One thing; five actors, one with three people behind it; grants, may-grant, leaves, revokes, texts, purge requests, vouches, admin and write successions, apart and joined. Somebody is in under two names, keeps things back and names them, is put out, makes up anything at any date, and picks the order in which each node hears each commit.

**What the plays show, and do not**: in 6,000 with somebody who lies no fault was found. A fault is something unshown: one reading otherwise than another, or a commit of hers counting. Of these, 1,064 ended with a side shown somewhere, 25 with somebody in asked, 218 with who comes new asked. That is no proof. Of 400 plays each with a rule left out, the check finds what was had counting unshown (2,727 steps), names against what was not heard of (8), names for what came after the date (42), and unspoken role commits falling (24). It does not find the others; of those, answers, named ahead, the key level, sides from who let one in, and what came first are shown by a story each. 8 (at once) and the last part of 9 by none.

**Not modelled**: two actors behind each other, two hostile together, blind stores, sealing of data keys, snapshots, read successions; may-grant, leaves and write keys beside somebody who lies, but in stories.

## Turned down
| rule | smallest counterexample |
|---|---|
| What a node had counts until a first vouch (the old design: notes/studies/actor-keys.md, Old commits) | two nodes with the same commits read otherwise, unshown, and for good where nobody vouches; the cost stood there already |
| A role commit does not count until named | Mallory minted T and let F in; F revoked her. F's keys change, and Rita hears so before any vouch. Mallory is admin, and revokes F. The vouch rests on F's role and comes too late (modelled) |
| It counts until an answer | the lost phone makes a friend an admin at every node (modelled) |
| What stood in the last reading is its author's | Mallory, an admin, vouches for a grant made up by F's old keys, and is revoked. It stays (modelled in an earlier form) |
| A succession is held back at a node until its answer comes | the phone writes on as F until somebody opens T (argued) |
| A name speaks against every change | Cat, above (modelled) |
| No name outlives who gave it | F revoked the founder and names its own grant; after its next change of keys it would have to name that again by a role that rests on it: no rest (modelled in an earlier form) |
| A key is sealed only by what no fork touches | F founded T. Until somebody of F's opens T, no data key could rotate there, and the lost phone reads on. Each side seals by its own reading, as in any fork |
| Without a side everybody is asked | each newcomer after a founder that left (modelled) |

## Open, for Tess
1. **Until somebody who may vouches, a role change signed with replaced keys is shown as a fork**, each node staying on what it read before. May vision say so? It leaves this open now.
2. **The lost phone gains something**: at a node it reaches before the news does, what it signs there counts until somebody of Ann's, or another admin, opens the thing. Today it counts until the news comes. The other way, whoever once was an admin can take back all it ever granted. Is the first bearable?
3. **Who comes new trusts who let it in** for what stood before. Is that right where a founder is long gone and cannot speak? Else each newcomer is asked.

## Attacked
By somebody with no part in the design. **Modelled** here = its `attacked`, each story beside a control. What is said of **today** is read from the spec, not run.

**The principle stands; rules 4, 5, 8 and 9 do not as they are written.** No two nodes were found that read the same commits otherwise with nothing listed. But one honest node that knows little can settle a fork wrongly for everybody, and then nothing is listed at all.

**1. An admin who was away ends, unasked and for all, what it had not heard of** (5, 8, 9; modelled). F revoked Mallory; F's keys are replaced on a laptop without T. Olga, an admin by the founder, comes back after a holiday, or starts a new node, and gets all at once. She had nothing in time, so her node answers with no names. Mallory is an admin again at every node, also where her revoke was held, and no fork is shown.
- **Who**: nobody need be hostile. Mallory gains her role. A hostile admin can do it on purpose, and no revoke in its name is seen.
- **Undone** by F's people once they open T (modelled), or by an admin who had the revoke (argued). If Mallory revokes F before that, it is a fork: who heard her first stays with her, F out (modelled).
- What stays wrong has this only for when F's people are gone. It needs no more than that Olga is quicker.
- **At fault**: the silence of an answer is read as a word against, though its writer knew nothing. **Today**: the same for one who was away (spec/actors.md §5.5); a new node is pending and asks.

**2. Who was an admin takes back all it did, by a date** (9 with 8; modelled). F revoked Mallory. Olga then lowered F to read or write, naming that. Whoever holds F's admin key replaces the keys, dated before everything. Olga's node had it all, but by that date nothing was in time: it answers with no names, and Mallory is back at every node, unshown.
- This is the choice that What it gives up says is avoided. The last part of 9 covers only an actor with no role at all. A clock that runs slow does the same to honest people, for what was done since.
- **At fault**: 9. **Today**: not so, by the text: such a taking falls to Olga's later lowering, so her node names the revoke (spec/actors.md §5.5).

**3. A new node of an old member reads T as of the day that member was let in** (4; modelled). The founder let Mallory in, then Rita, then Olga, and revoked Mallory. Its keys changed, and it is gone. Rita's phone reads Olga in and Mallory out; Rita's new phone the reverse, from the same commits. It is listed there, and she is not asked. A new phone that writes would seal to Mallory (argued).
- "The basis does not reach it" is taken for "the inviter did not count it", but it may only be younger than the grant. It is the same for who was away.
- **At fault**: 4. **Today**: the new phone is asked. So this is worse, and it answers Open, for Tess, 3: who let one in knows nothing of what came after.

**4. One rival puts in question all that F does from then on** (1 and 3; modelled). Whoever ever had an admin key of F's signs one succession beside the honest one. Every later role commit of F's came of the keys that it replaced, so each is asked about it, F's own vouches too. F can therefore never clear itself: only another admin's name does. Where F is the only admin, nobody can.
- Who went by the honest keys first reads on, with one more entry listed per role commit. A new node as in 3 reads none of F's later grants and texts until its user picks the keys (the picking argued).
- Each further rival wants every name again (argued), so somebody long out can make others write for ever.
- **At fault**: the principle has no end for a rival, as no list ever comes. **Today**: the same for texts (spec/actors.md §4.2); for role commits T is pending.

**5. The price is higher than What it gives up says** (modelled, each).
- **The phone silences who would answer.** At Olga's node, before the news, it revokes Olga, naming what its own role rests on. When the news comes her node stays on that side, has no role, and says nothing. If F's people do not open T, and no other admin is left, the phone's friend stays an admin there. Today this ends when the news comes.
- **By a rival that arrives first it is for good.** At Rita's node the phone is F. No answer ends what it signs, as those keys are not older, and what Ann signs as F does not count there, until Rita's user chooses. Today the same.
- Its worst is a revoke of each reader that says erase, at each node it reaches first: what these held is deleted, and no answer brings that back (argued; today the same).

**6. The inviter picks what a newcomer reads** (4). Wim may only let others in to write. He holds a grant that the phone made up, and lets Rita in by a grant whose basis names it: D is an admin at Rita, unasked (modelled). Left out of the basis, an honest revoke is not taken either. So may-grant, or the text of a link that gives it, is enough to choose admins for whom one lets in, until an answer comes.
- Two inviters who differ get the newcomer asked. Anybody whose grant could once have applied can be the second, one revoked too, so the question can be forced on whoever is let in.
- **"Reaches" is not well defined.** By spec/commits.md §2 a basis names only the newest commits, and reaches the rest through theirs. Nora counted a made-up grant c and then let somebody in, which stands. Olga does not count c, but her basis names Nora's commit and so reaches c: whom Olga lets in goes against Olga (argued). The model keeps for each grant the whole set of what counted, which no header says.
- **Today**: pending, and asked.

**7. Texts out of view, and some lost** (2; argued but for the first).
- Anybody behind F who may write there can bring it about at will, as each succession does it. Where F alone writes T, every reader's page is empty until one of F's people opens T. Where there is another writer it is short, as that one names what it had in time.
- **Lost**: an app at a writer finds the page empty and writes a default; when the text is named the later write wins. Also, a snapshot by old keys that only readers had in time is named by nobody once F's people are gone, and others' writes that were dropped under it go with it.
- **Purges too**: a purge request of F's stops counting until named, so what it deleted can come back from a node that had not heard of it.
- **Today** what was had in time goes on counting at who had it, so this is the cost of the principle.

**8. "Shown" is less than it sounds.**
- `forks` (core/osis/src/forks.rs) can say "revoked" or "new keys". A grant or a vouch in question is neither. It lists at most 64, which somebody hostile can fill.
- Where nobody answers, as with a founder gone, each role commit of F's on T stays an entry for good; after a rival, each later one too. The harmless and the hostile look alike, and nobody is told. An actor whose people open T after each change gathers none.

**9. Words and vision**
- 8 by its letter answers only "where no answer stands", and nothing says that one names what another's answer left out. Built so, one empty answer by a hostile admin silences everybody. The model does name it.
- 5 by its letter also ends what somebody else named. The model does not.
- 9, last part: vision takes the earlier of the claimed and the received time. 6: vision lets only those vouch who still have the role. Both are changes to vision, not what it leaves open.
- 2: vision speaks of old commits newly received. That a text already held goes out of view is a reading of it, and Tess should see it as one.

**What the model's runs do not show**: the check for unshown differences passes a node as soon as any fork of any actor's keys is known there, and the modelled writers write no vouch that is itself in question, so beside a rival F's people say nothing. Plays with a rival therefore test little.

**Tried, and not broken**: a difference with nothing listed; a made-up grant after an answer by somebody who had heard all; an honest line ended by an answer to a rival; something named ahead; holding back an honest commit by rule 7, as whoever names a commit holds it and hands it on (the last argued, the others by `hand` and `attacked`).

**Left**: two actors behind each other, where who is in and whose a commit is may turn on each other; blind stores, which have no inviter and so no side by 4; sealing of data keys; leaves beside somebody who lies. None is cheap in a model of one thing.
