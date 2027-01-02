# What cannot be had
> Summary: What no design of roles, actors, keys and revokes can give, and why: the facts behind it, equal admins, replaced keys, reach of a revoke, deletion, keys in rings; and the rules that were tried, each with the smallest story that breaks it. Read before looking for a rule that keeps all wishes at once.

Each rule turned down here looks right at first, and most were built or modelled before they fell. So look for your idea here first. What is **proved** rests on one argument: two stories that look the same to a node, commit for commit, ask for opposite answers. **Run** means found in a model, and **argued** neither.

F is an actor with a thing A behind it, and T is a thing on which F has a role. Mallory was behind F and has been put out. Bob, Alice and Carol are admins of T.

## The facts that all of it comes from
1. **Nobody outside an actor sees who is behind it.** All there is to judge a commit by is the keys that signed it. Whoever holds the same keys is the same to everybody outside.
2. **Keys that were replaced sign for ever.** Nothing takes them back from who held them.
3. **Who writes a thing picks its date.** A rule that leans on a date stops only honest people.
4. **When something arrived is known to who received it, and to nobody else.** That is the one real evidence there is. Others have it as somebody's word. A peer also picks the order in which it hands things over, so arrival may decide what a node says and which side of a fork it is on, and never what counts for everybody.
5. **An ID can be named before anybody has seen what it names.** So "I had this" cannot be checked.
6. **A statement outlives the standing of who made it.** Each kind (a vouch, a list, an answer, a snapshot) needs a rule for when its writer is put out.

They come down to one question: when somebody is put out, what becomes of what they did before, that others see only after?

## Equal admins with nobody above them
**A fork between two admins who revoked each other cannot be settled for everybody** (proved). Alice revokes Mallory, and Mallory signs a revoke of Alice with an earlier date. Swap who is honest, and the commits are the same. A rule that reads signed data alone lets the revoked admin pick the winner, or lets nobody win, or lets somebody else's signature decide. Age does not help, unless what counts is to depend on more than what is held.

| tried in place of forks | why not |
|---|---|
| The earliest date wins | a revoked admin takes the thing back |
| Two who revoke each other are both out | one hostile admin puts out all the others |
| The majority of the other admins | with fewer than three there is none |
| A role above admin, to be handed on | two handed on at once make two of it. Who has it by the thing's record, for good, is a hidden admin whom its users cannot change |
| **Ranks**: an admin touches only grants of those it outranks | one key can tell two stories about its own past: two handovers dated back, each silent about the other. So any key that was ever senior can take the thing back. No failure was found otherwise (300,000 worlds: `git show 296dcb546f:core/test/roles-model/src/paths/rank.rs`), and a hostile junior admin could do little, so ranks may return for that alone |
| **A public chain** that orders each lowering of an admin | it works, and then adminship can be handed over for good. But revoking an admin takes internet access, and osis hangs on one chain. To post only a hash of many does not do: Mallory posts one of a revoke of herself that she shows to nobody, sells the thing, and then shows it. Each has to be readable there, 200 to 400 bytes, and the successions of actors too |
| A witness that one thing trusts | the only other real prevention. It is a trusted party |
| Payment channels, or bonds against signing two stories | locked money; and a bond punishes a fork without preventing it |
| **A key on paper that no admin can revoke** | the owner taking a thing back and a revoked admin taking it over are the same commits: issues/recovery-design.md |

**The mint admin is no way out**: it is an admin like any other, and what it was is history.

## Keys that have been replaced
**No rule tells an honest old commit from one made up with old keys** (proved). Node O holds, each by keys that were current when it came: F lets in X as an admin, and X revokes F. Then a succession of F comes, dated before both.
- F is Mallory's own actor, X is Bob, whom she let in, and the succession is her revenge. Both commits should stand, or Bob loses T.
- F is an account that had just put out Zed, and the succession is honest. Zed had shown O a grant to his friend X. Both should fall, or the friend has T.

O holds the same commits in the same order. The full argument: `git show 9513334515`, What cannot be had. So the design treats what nobody has spoken for as a fork, and what follows cannot be had:
1. **An end, for everybody, of a fork of an actor's keys** where somebody hostile made one side. Outside there are only keys to see. Each node stays on the side it had and is told.
2. **Knowing a rival from an honest succession made apart.** Those behind the actor can, as they see who made it. Nobody else can.
3. **A blind store that tells the sides apart.** It serves both, each with room of its own (spec/sync-store.md §5 Sides).
4. **An actor's name being its own.** Who holds a replaced key can, with a word of somebody who may write T, have a text stand there as F's. It gives them no more than their helper has.
5. **That nobody who left lets anybody in.** Who left and was deputized can still do so by an old date, until an admin puts them out. To have a node do that unasked did worse: a made-up leave then became an admin's own act.
6. **That an answer survives whoever it should end**, and **two wishes at a list**: issues/attack-on-the-rules.md, What is left of the first attack, and Two wishes that clash at a list.

Rules for whose a commit is, turned down (run, but where said). The studies with the plays are in git: whose-commit.md, actor-keys.md and succession-rules.md, in notes/studies at `c0b144735b`; an older whose-commit.md, attacked in full, at `1bd433a115`.

| rule | smallest story against it |
|---|---|
| What a node had before the new keys counts there, for good or until F answers | two nodes with the same commits read otherwise, and nothing shows it. Where nobody answers it stays so |
| Nothing by old keys counts until somebody vouches, role commits too | Mallory minted T and let F in, and F revoked her. F's keys change, and Rita hears that first. The revoke is hidden, so Mallory is an admin and revokes F, and the vouch that comes then rests on a role that F no longer has |
| It counts until an answer comes | a lost phone makes a friend an admin at every node |
| What the last reading took to be F's stays F's | Mallory, still an admin, vouches for a grant made up by F's old keys, and is revoked. The grant stays |
| A succession takes by its date what F did since, as an act of F's | it closes both stories above. But F leaves T later, for reasons of its own: that strikes the taking, and Zed's friend is an admin with nothing shown |
| A node holds a succession back until its answer comes | the lost phone writes on as F until somebody behind F opens T (argued) |
| A name speaks against every change of keys | Ben puts Cat out of F. Cat lets in D by the old keys at Ann, who has not heard, and Ann's answer names that. D is in for good |
| A name falls with who gave it, without exception | F names its own grant, and after each change of keys has to name that by a role that rests on it. It never comes to rest |
| An admin who had nothing in time answers for F | F revoked Mallory. Olga comes back from a holiday, and her node answers, naming nothing. Mallory is an admin everywhere, unshown |
| Who comes new goes by what their inviter counted | whoever may let others in picks who the admins are for whom they let in |
| Every judge asks for a signature by each rival key | anybody who was ever behind F stops F for good by making a rival |
| A replaced key is treated as an actor that was revoked | a revoke takes all that rests on the key, on every thing: snapshots that alone hold old text, grants to others, vouches. What an actor may do does not change with its keys, so no rule about that should run |
| A set of keys stays current unless all that it came of is replaced | 373 of 60,000 runs left the last honest set beside another one |

**An actor whose grants outsiders can judge by** would do away with most of this, as a commit could be followed along a path of grants. But then everybody who meets the actor sees who has a role behind it, and that is what actors are to hide. Shown only to who needs it, it took a secret for each grant, blinded names of seals and a state for what could not be told, and a revoked party was still accepted once by nodes that had not seen it act. To write an actor's keys on each thing, in place of one key unit, shows as much, costs a write on each thing at every change, and the revoker would have to know them all. To list the keys behind an actor without names shows the shape of who is there. Proofs in zero knowledge over a hidden history of roles might give both. Nobody was found to have built rules like these.

## How far a revoke reaches
1. **Not everywhere at once.** Behind an actor a revoke works only once the actor's keys are replaced, and then the keys of each thing below. Where the revoker may not do that, or does not know the thing, somebody who does has to come first. This is best effort by vision (vision/permissions.md, Indirect revocation; issues/revoked-party-reads-until-actors-rotate.md). Letting whoever only reads replace the keys for read closes most of it, but then keys come to rest more seldom.
2. **Not without loss.** What nobody still in had received by then falls, honest or not, since an honest late commit looks like one made up later. What is wanted again is done again.
3. **Cancelling, dropping and not noticing** (proved: notes/studies/revoke-reach.md): that a write others took in can be cancelled, that replaced data is dropped, and that nobody can tell whether a node compacted. They collide where a node drops what was replaced by a write that is cancelled later.

| tried for which of a revoked writer's writes count | why not |
|---|---|
| By the time each write claims | the writer picks it |
| All that was made without knowing of the revoke | a hostile writer never knows of it |
| By what each node received first | the revoked writer races the revoke, and nodes read otherwise |
| By claimed time, but for role commits alone | a revoked admin lets people in by old dates for ever |
| A revoke that does not act backwards | by arrival nodes differ, and by one chosen peer there is a coordinator |
| A longest reach for it, in time | nodes disagree on when it arrived, and one that was offline for longer breaks it |
| A cancelled write that still hides what it replaced | whoever is revoked can blank anything older, for good |
| Readers check what a list leaves out | only its writer knows what it had received. A rule that a list cannot let go of what its writer's own role rests on lets somebody revoked change that role by an old date, for good |
| A snapshot's word on what its writer had received, taken as a receipt | its writer can claim commits that are signed later |
| Naming a bound for each source, a chain, or counters, in place of commit IDs | a second commit signed on the same counters cannot be told from the first once that is forgotten; and a restored backup voids honest writes |

Rules for grants and revokes on one thing that were turned down, with what is proved of those that hold: notes/studies/what-stands.md and notes/studies/vouching.md.

## Reading, and deleting
- **Reading at once, and never reading by a role that has ended** (proved). A new node holds a thing's record alone, and cannot know what has not come. So osis reads at once, and waits for a complete pass before it does what cannot be taken back.
- **Deleting at once, and a revoke that undoes what the revoked did** (proved). The last copy may be gone when the purge is judged invalid. Vision accepts that (vision/abstract-model.md, Purge).
- **A purge that always holds, and a revoked key that erases nothing** (proved). Whoever was revoked dates a purge back. osis takes the second, so a purge goes with the role that it was made by. To keep a purge where it was applied makes two nodes with the same commits read otherwise, and no settling time before deleting is right.
- **What is deleted stays deleted, a node may be away for any time, and no trace is kept** (proved). A node that has forgotten a deletion cannot tell an old write from a new one.
- **A snapshot that says who wrote what it carries.** Of a carried write a later node holds no header and no signature, so it has the snapshot writer's word alone. A snapshot is therefore trusted for the value, and not for who wrote it, when, or that they might. To let it speak for nothing, or to judge it by its writer's role at its date, makes nodes differ where some had dropped an earlier snapshot under it. To let a snapshot carry its writer's own writes alone fails as well: nobody could then take a replaced value out of a commit whose author never comes back (notes/studies/snapshots.md).

## Keys that open each other
Whoever holds a key of an actor acts as it, so where the actors of two things read each other's thing, a leak of one is a leak of the other. No way of sealing takes that away. Sealing to people in place of actors, forbidding such rings, and replacing keys whether due or not were each followed to their end: notes/studies/nested-keys.md.
- **A revoked reader keeps what it opened.** No key takes that back.
- **A secret for each role** in place of one key for each thing: one has to hold a key to learn that one has lost a key, and whoever has lost the role is handed enough of the past to go on.
- **A key that lets whoever has it delete** at a blind store goes on working once they are revoked, or the store has to learn which blobs are of one thing.
- **Proving an actor by opening something sealed to its keys** served a party that had been put out until the next change of keys, and shut out one that was behind.
