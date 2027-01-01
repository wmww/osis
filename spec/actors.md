# Actors
> Summary: Who acts, and by which keys: actors and their key sets, successions, the keys a node goes by where several succeed one, when a commit is authored and what a succession takes by its date, words, hidden role commits, who wrote a commit for those behind its author, the actor of a thing and its seeds, when keys are due and who replaces them, closing.

**Principle:** a thing has grants, an actor has keys. A grant names an actor, and whoever judges a commit sees the actor's keys and nothing behind them. What a party takes by a date it writes, it takes as in any act of its own.

## Properties
- **Opaque**: whether an actor has a thing behind it is seen by all who know it, and that one with none is a node's own, a link's or the public. Who may act as an actor is seen by those with a role on the thing behind it, and by nobody else, but that one just revoked sees who was left. Others see that its keys changed, at which level and when, and by the size of what a succession carries roughly how many have a role behind it. Somebody who dials nodes sees how many an actor names.
- **Two questions**: whose commit it is goes by the keys that signed it (§4); what its author may do goes by the grants on the thing written (spec/validity.md). A succession changes nothing in the second, a grant nothing in the first but who may speak a word (§5) and what a date takes (§4.2).
- **Had in time stays**: replacing an actor's keys hides nothing for which somebody has spoken who is still in, or has the role for it on the thing written; nor, until an answer is given there (§5.3), at a node that had it in time.
- **One out takes nobody along**: at a node that had read a thing, whoever is revoked there, has left, or was left less than what it takes to do the like, takes from nobody what they had of it by replacing keys of its own or by leaving, whatever date it writes, but where the revoke itself rests on what that takes. Then it is a fork, and the node stays on the side it was on.
- **Replaced keys give nothing**: at a node that goes by a succession, nothing made up by the keys it replaced is authored, but by a word of one with the role for it on the thing written, on a side of a fork, or, where write keys alone went, once an admin succession comes whose author had not heard. So who holds one and somebody who may write a thing can have a text stand there as the actor's, whatever its date, and with an admin of it a grant. That gives nobody more than the helper has, falls when the helper is revoked by a list that does not name it, and those behind the actor see that who wrote it is out. All else they can do is leave a fork of the actor's keys (§3.3), or one of a thing at a node they reached first.
- **Nothing behind, nothing replaced**: nobody takes anything from anybody by replacing the keys of a node's own actor or a link's, whoever holds them.
- **Honest successions settle**: where those left behind an actor hold the keys that successions made apart gave, the next one ends the fork at every node, with no user.
- **Determined**: which commits are authored at a node is a function of the commits it holds, when each came, and its trust set (§3.2).

## 1. Actors and keys
- **Actor**: whoever may hold a role on a thing. It is no thing: it holds keys, and nothing is granted on it or written to it. Its **ID** is the hash of its **record**, which holds its first **key set** (spec/wire.md §3). Text form: 43 characters of unpadded base64url.
- Its **kind** is set by its record:
  - **owned**: the actor of one thing for good, the thing **behind it**. Its record holds `of`, a hash of that thing's tid and 32 random bytes, which tells nobody else of it (§7). Its keys' seeds stand on that thing, and successions replace its keys (§2).
  - **freestanding**: any other, with nothing behind it. It keeps its first keys for good, and a succession of it is bad input. These are a node's own actor (spec/sync-set.md §1), a link's (spec/links.md §1), and **the public** (spec/permissions.md §1.1). A lost node gets a new one, a spent link a new link.
- **Key set**: one **acting key** for each **level**, admin, write and read. The one for write may be that for admin, and the one for read that for write. Each key signs, and is sealed to (spec/crypto.md).
- A **key** is named by its **ID**, a hash of its public keys. Its **level in a set** is the highest it stands for there.
- **Key unit**: the record of an actor and its successions, in the clear but for what these tell (§7 Told). It is no secret to who knows the actor, though a node may refuse to give it (spec/sync-opens.md §4). It names no thing and no other actor.

## 2. Successions
A **succession** gives an owned actor F new keys in place of some. It is an object of its own, signed by F (layout: spec/wire.md §4 Successions), and no commit. It names the sets it replaces, at least one, each by the ID of the succession that gave it, the first by F's own.
- **Admin**: it is signed with the admin key of each set it names, and gives a new **admin set**. The admin sets that these are of go with all their keys.
- **Write**: it names sets of one admin set, is signed with the write key of each, and gives new keys for write and read. With that admin set's admin key these are a set too, a **write set**, **of** that admin set. The first set is an admin set, and each admin set is of itself.
- **Read**: a write succession that gives again the write key it is signed with, and so replaces the read key alone. What is said of write successions holds for it.
- **Closing** (§9): an admin succession that gives no keys.
- **Handing over** (§8): one signed as an admin succession that names, in place of keys, another set of F's.
- **Puts out**: it says which of the sets it names it does not go on from: not all of them.
- One that names what it may not, or lacks a signature asked, counts for nothing. While a set it names is not held it waits. A name of a succession of another actor is bad input. So is a signature that does not verify under a key of F by those named, and a `ts` more than `MAX_DRIFT` ahead waits (spec/crdt.md §2.2). Nothing else is asked of it: no date, word, grant or other succession.
- Several sets may have one key. It is a key of each.

## 3. The keys a node goes by
### 3.1 Ends
- A set is **replaced** by the admin successions, and those that hand over, that name a set of the same admin set; where there are none, by the write successions that name it. Several are **rivals**. A set that nothing replaces is an **end**.
- From the first set a node goes on, by each succession it picks (§3.2) of those that replace the set it is at, to the set this gives or hands over to. The ends it comes to are **current** there. Where it comes to none, it goes as if nobody handed over.
- The **line** of a set is that set and the lines of those its succession names and does not put out. A node **goes by** the successions that gave the sets on the lines of its current ones.

### 3.2 Which it picks
Of rivals a node picks, at each set alone:
1. **behind F** (§6), only those from which a way leads to an end that was made by one who is in, as was the admin set it is of, where there are any;
2. of these, the ones in its trust set, where there are any;
3. else all.

- The **trust set** (spec/validity.md §5.1) holds, beside takings, the successions a node goes by at the end of each batch, and no others. So of rivals a node goes by what it had first, and by both where they came in one batch.
- Where things have roles on each other, 1 may turn on itself: a rival left out by it a second time within one batch stays out until the next.

### 3.3 Forks of keys
Several ends, whether or not the node comes to them, are a **fork** of F's keys. A node reports it, and its user may choose one (spec/validity.md §5.2). It makes nothing pending by itself.

## 4. Authored
A commit names one author, an actor F, and is signed with one or more keys of F.

### 4.1 Signing
A node signs with the key of the lowest level that will do, of **each** end of F's keys that it holds, those it does not come to among them. That is at least write: a key for read signs no commit.

### 4.2 The rule
A commit c is **authored at level l**, for a thing T it writes, where it **passes** at each current set of F. There it is asked about the last sets of that one's line that it has a key of for l: is signed with a key of level l or above of. For each succession S on the line that replaced one of these,
- it is not asked, where S is a write succession and l is admin or c is signed with the admin key of the set;
- it came **in time**: the node received c at an earlier millisecond than S, and by the `ts` of S, both by its wall clock, or S does not take it by its date (below); and S is not answered on T for the role that §5.2 asks of a word for c (§5.3);
- or a **word** for it against S stands, at level l (§5).

Where it has a key of no set on the line, but of one that came of one there, it is asked about what there replaced the last of those, and only words count.

- Each part of a commit is judged so on its own thing, as words are.
- A part counts for no more than the highest level it is authored at (spec/validity.md §1.3). One authored at none that it needs is **unauthored**.
- When each commit came is kept with it, for as long as it is held.
- **What a date takes**: what a commit of F does on T that a node received before S but after S's `ts`, S takes by **takings** of F's on T, one for each need (spec/validity.md §1.1): what its part needs of F's grant on T, in each way it may stand, but any role for a self-revoke. A word of F's for another commit of F's (§5.2) is taken by what takes that which it speaks for, each such part by itself. These are F's at every level, and ordered by S's key, (`ts`, F, ID of S). A list or a word on T that names S speaks for them. Nothing else of S is judged on T.

### 4.3 What an unauthored one is
- It is **hidden**: it counts for nothing, as if not held. It is not dropped for that. It counts from when it becomes authored.
- A node that goes by a succession takes no content commit signed with replaced keys alone, unless with a word that stands for it, or where, behind the author, it would speak for it: it acts as the author, and who wrote it is in (§5.5). It counts from its word on. A role commit it takes as spec/validity.md §1.9 says, whatever became of the keys.

## 5. Words
### 5.1 Form
A **word** is what a role commit W on T says for a commit c on T, against a lowering on T or a succession: that this one does not take c.
- W **names** commits, and states what it is **against**: lowerings, by their commit IDs, and successions, by theirs. What it speaks for by a succession's ID is what that takes by its date (§4.2). It speaks for each commit it names against each of these. The list of a lowering speaks also against that lowering itself.
- The basis of a role commit (spec/commits.md §2) names commits in the same way.
- A **vouch** is a role commit that holds words and nothing else.
- Against what the node does not hold, a word says nothing yet.

### 5.2 When it stands
- **Against a lowering**: spec/validity.md §1.7.
- **Against a succession of F**, for a commit c of F, at level l, where W is itself authored at l, and
  - W is by F too; or
  - W's author had the role l on T just before W, by a grant that stands, and no lowering since struck that, but one against which a word for c stands. For a grant write, a vouch or a purge the role is admin, whatever l is.
- **No word holds itself up**: what stands by words is the least set for which these rules hold.

### 5.3 Answers
A succession S of F is **answered** on T, for what needs a role of a word, where a word against S, whatever it names, stands there for that role, by F or by an admin of T. The answer is a **taking** (spec/validity.md §1.1), one for each S, T and role, write or admin, that stands by any of these words and strikes what counts by having come in time.

### 5.4 Hidden role commits
- A hidden role commit of T that could have applied (spec/validity.md §1.9) **may matter** while each word it lacks is against a succession that leaves this open. One of F's does not where somebody answers it on T for admin whose grant there no other than F would lower were all that is hidden read as authored.
- It **matters** where, were all that may matter read as authored, an act on T would stand or fall otherwise, one of its own among them.
- A node that has not read T holds T **pending** (spec/validity.md §5.4) while one matters. Its user may choose: to take one as authored, or to read T without them.
- One that **has read** T, having had read or above there by its own reading at the end of a batch before, keeps its reading. So does a blind store always: a hidden role commit gives nobody anything there.

### 5.5 Words written unasked
After each batch, and before it replaces any keys, a node writes on T, at once, all the words it has to say there against successions it goes by. It has one to say for a commit c of F against S where c does not pass S but in time, the vouch itself does, the word would stand (§5.2) and none does, and
- the node counts c, or would were no succession answered (§5.3), and received it before S, and by the `ts` of S or where, read with nothing trusted (spec/validity.md §5.3), S surely takes none of it by its date. So it says nothing for what it counts by its side of a fork alone; or
- it wrote c itself, or is behind F and who wrote c is in (§6), whenever that came; but not where c is signed only with keys of an end that the node does not come to.

Commits that it has the same to say of go in one vouch. It speaks as an actor whose word answers, where it has one. An admin of T that has a word for none of the hidden role commits S asks about there answers S by a vouch that names nothing, where nobody has for admin and this would.

## 6. Who wrote it
- **Behind an actor F** are those with a role on the thing whose actor F is (§7).
- **Second signature**: beside the one by F's keys a commit, and what a succession tells (§7), carries another, by the actor G through which its writer has its role on the thing A behind F, made as for a commit on A, and sealed under A's data key. Where G has a thing behind it, that one carries another in turn, and so on in to an actor with none. So whoever is behind an actor knows who wrote, one step in. A commit signed by an actor with nothing behind it has none.
- Who wrote c **is in**, at a node behind F, where
  - G has the role on A, by the grants there, that acting at the level of c takes; and
  - the keys of G that signed are current there or, where the node is behind G, who wrote it there is in.
- Its sealed bytes are fixed by the header (spec/commits.md §1). A copy of a commit whose bytes are absent or do not match is bad input. One that whoever is behind F opens and finds false is by nobody who is in.

## 7. The actor of a thing
- An admin of a thing A gives it an actor: it mints an actor F for A (§1), and writes F's ID with the 32 bytes to A's `actor.0`. An entry whose bytes and A's tid do not hash to the `of` of F's record, or whose F is freestanding, is no actor of A. A thing starts with none, and may be given one at any time. A grant meant for those with a role on A names F.
- **Named again**: where no entry naming F stands under a key of A of a floor (spec/keys.md §8) at least that of A's newest current key, an admin of A that holds one writes it again under that key, as who was let in without history opens none before it.
- **Several**: admins may do so apart. A then has each of these actors, and all below holds for each.
- **Seeds**: every key of F has a seed. It stands on A, sealed to each actor that is **to have it**: each with the role of its level or above on A, that has a current key of that level with a valid KEM key (spec/crypto.md §1), and is not left out (below). It is sealed to that one's current keys of the level, all together.
- A seal of a seed of F's counts only on A, and only from an actor with the role of that seed's level there, signed at that level (§4.2). What another thing says of F's seeds is as absent, and of an actor whose thing a node does not read it knows no seal.
- Whoever opens a seed checks it against F's key unit. One that does not give a key of F is read as absent.
- **Told**: beside a succession of F goes a sealed and padded part that only those behind F open. The succession holds its hash, and counts, and is passed on, without it. It holds who made the succession (§6), and
  - the new seeds, each sealed to every actor that is to have it, as they stand on A;
  - its **causes**: the role commits on A that made it due, whole; and
  - **whose roles these took**, by actor.

  It is sealed under the newest data key of A that its author held from before the causes, and where there is no cause under A's newest data key. Whoever is behind F opens the seeds, which decides nothing, and takes the causes as if they had come on A. All else it says, of seals as if its author had written them on A, counts only while who made the succession is in (§6), whether or not the node goes by it.
  - Whoever syncs F's key unit holds it with the succession while an end (§3.1) has a key this one gave anew, and asks for it where it got the succession alone. After that nobody holds it: those behind F have it by A's own commits, and keep who made the succession. So one who syncs F alone sees how large what each current set was told with is, to a power of four.
  - A node behind F that lacks it does not take who made the succession to be out for that.
  - So a revoker whose succession reached an outsider alone, and who is then lost, leaves the new seeds to those behind. Where two in a row are lost so, one behind F who lacks the data key that the second told under opens no new seed. It holds no key of an end, so it replaces nothing, and waits until somebody behind F, or a store of A, is up. What it writes meanwhile counts by the word it then speaks (§5.5).
- A node opens what is sealed to it, in a cause too, whether or not the commit it came in pends: opening decides nothing.
- **Left out**: a seed of a key k is sealed to no actor G one of whose current keys, of whatever level, leads back to a key that k replaced, or that one before it replaced, or to another first given with k. A key **leads back** to each key that its own seed is sealed to, and to all that these lead back to, by what a node behind them holds. One behind G that holds no seal of a current key of G takes that key to lead back. The seal is added once it does not.
- Whoever holds a seed of a key current there adds the seals to those that are to have it and lack one, but none of a key that is due (§8), and, while a cause of a succession that gave the key is not held, none to an actor whose role it says that these took.
- The seeds of the read keys of the sets on the lines of F's current ones (§3.1) stand under A's data key and go with its history (spec/keys.md §7). Those of a set put out do not.

## 8. Replacing keys
- **Tended**: a node behind F tends the ends of F's, but not one that it does not come to and that is due by what is so in its reading but not surely (spec/validity.md §5.3): that a seal is to an actor without the role, or that who made it is out. That one is the other side's of a fork behind F.
- **Due**: a key of an end that a node tends is due, where the node may replace it, if
  - its seed is sealed, on A, by a seal that counts, to a key of no end, or to an actor without the role of its level there;
  - each end that has it was made by one who is out (§6), or the admin set it is of was; or
  - the node acts through an actor that is to have its seed (§7), and does not open it.

  Rivals by people who are in are ended by who made the latest, by (`ts`, ID): of the admin sets that they are of, or where that is one, of the write sets. They make nothing due otherwise.
- **Who**: where the read key alone is due, of one end, a node that holds its write key makes a read succession. Else one that holds the admin key makes an admin succession, and one that holds the write key alone a write succession, in each admin set by one who is in.
- **What**: it names each end that its writer tends and holds the key of, and no other set. It puts out those that it does not know to be made by one who is in, and of an admin set that was, but its own current one. New seeds are random, and sealed on A to the actors that have the role.
- **When**: whoever revokes or lowers on A at once: F's keys, then those of each actor that these make due and that it may replace. Anyone else after a complete pass (spec/sync-status.md §1), where it is still due.
- **Handing over**: whoever made an end and surely is out hands it over to the end of those still in, where that is one, of another admin set. So those who had its line first come to the keys of those still in, also where none of these holds a key of it.
- Words come first (§5.5), then keys.
- **Rest**: a node by itself comes to a point where it has nothing due that it may replace and no seal to add, whatever roles things have on each other.

## 9. Closing
A closing succession leaves F no current key. What was authored stays so by §4. That is all by which an actor ends. Those behind A close its actors when A is destroyed or expires. Its rivals are a fork as any.
