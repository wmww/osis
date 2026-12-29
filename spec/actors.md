# Actors
> Summary: Who acts, and by which keys: actors and their key sets, successions, the keys a node goes by where several succeed one, when a commit is authored and what a succession takes by its date, words, hidden role commits, who wrote a commit for those behind its author, the actor of a thing and its seeds, when keys are due and who replaces them, closing.

**Principle:** a thing has grants, an actor has keys. A grant names an actor, and whoever judges a commit sees the actor's keys and nothing behind them. What a party takes by a date it writes, it takes as in any act of its own.

## Properties
- **Opaque**: whether an actor has a thing behind it is seen by all who know it, and that one with none is a node's own or a link's. Who may act as an actor is seen by those with a role on the thing behind it, and by nobody else, but that one just revoked sees who was left. Others see that its keys changed, at which level and when, and by the size of what a succession carries roughly how many have a role behind it. Somebody who dials nodes sees how many an actor names.
- **Two questions**: whose commit it is goes by the keys that signed it (§4); what its author may do goes by the grants on the thing written (spec/validity.md). A succession changes nothing in the second, a grant nothing in the first but who may speak a word (§5) and what a date takes (§4.2).
- **Had in time stays**: replacing an actor's keys hides nothing at a node that had it in time, and nothing anywhere once somebody still in, or with the role for it on the thing written, who had it in time has spoken for it.
- **One revoked takes nobody along**: at a node that had read a thing, whoever is revoked there, or left less than what it takes to do the like, takes from nobody what they had of it by replacing keys of its own, whatever date it writes, but where the revoke itself rests on what that date takes. Then it is a fork, and the node stays on the side it was on. One not revoked, with a thing behind it, may take back by a date what it gave: also where it may only add others (spec/permissions.md §2.3 May-grant grant), those it let in.
- **Replaced keys give nothing**: at a node that goes by a succession, nothing made up by the keys it replaced is authored, now or after any later succession, but by the word of one who could have made the like, or on a side of a fork. One who holds replaced keys can leave a fork of the actor's keys (§3.4), or one of a thing at a node it reached before the succession did, no more.
- **Nothing behind, nothing replaced**: nobody takes anything from anybody by replacing the keys of a node's own actor or a link's, whoever holds them.
- **Honest successions settle**: where those left behind an actor hold the keys that successions made apart gave, the next one ends it at every node, with no user.
- **Determined**: which commits are authored at a node is a function of the commits it holds, when each came, and its trust set (§3.3).

## 1. Actors and keys
- **Actor**: whoever may hold a role on a thing. It is no thing: it holds keys, and nothing is granted on it or written to it. Its **ID** is the hash of its **record**, which holds its first **key set** (spec/wire.md §3). Text form: 43 characters of unpadded base64url.
- Its **kind** is fixed by its record:
  - **managed**: the actor of one thing for good, the thing **behind it**. Its record holds `of`, a hash of that thing's tid and 32 random bytes, which tells nobody else of it (§7). Its keys' seeds stand on that thing, and successions replace its keys (§2).
  - **fixed**: any other, with nothing behind it. It keeps its first keys for good, and a succession of it is bad input. These are a node's own actor (spec/sync-set.md §1), a link's (spec/links.md §1), and **the public** (spec/permissions.md §1.1). A lost node gets a new one, a spent link a new link.
- **Key set**: one key for each **level**, admin, write and read. The one for write may be that for admin, and the one for read that for write. Each key signs, and is sealed to (spec/crypto.md).
- A **key** is named by its **ID**, a hash of its public keys. Its **level in a set** is the highest it stands for there.
- **Key unit**: the record of an actor and its successions, in the clear but for what these tell (§7 Told). It is no secret to who knows the actor, though a node may refuse to give it (spec/sync-opens.md §4). It names no thing and no other actor.

## 2. Successions
A **succession** gives a managed actor F new keys in place of some. It is an object of its own, signed by F (layout: spec/wire.md §4 Successions), and no commit. It names F, the sets it **replaces**, the keys it gives and its `ts`. A set is named by the ID of the succession that gives it, the first by F's own.
- **Whole**: it replaces whole sets, at least one, each with all the write and read keys that came of it, and gives a new set. It is signed with the admin key of each.
- **Lower**: it replaces the write and read keys of sets, at least one, and gives new ones for both. It is signed with the write key of each. The admin keys stay.
- **Takes in**: a whole one names also the lower successions of the sets it replaces that its author goes by, whether or not who made them is in.
- **Closing** (§9): a whole one that gives no keys.
- A succession counts for nothing where it replaces no set, or names a set that lacks the key asked, whose key asked is not among those it is signed with, or whose succession counts for nothing. While what it names is not held it waits. A name of a succession of another actor is bad input. So is a signature that does not verify under a key of F by those named, and a `ts` more than `MAX_DRIFT` ahead waits (spec/crdt.md §2.2).
- It is judged by nothing else: not by its date, a word, a grant, or another succession. So what one gives adds a set, and takes none away.
- Several sets may have one key. It is a key of each.

Below, a set also stands for the pair of write and read keys that a lower succession gives. It **comes of** each set its succession replaces, and of what these come of. A whole one replaces with these also the lower sets that came of them, but those that came of itself, and comes of these too. The first set comes of none.

## 3. The keys a node goes by
### 3.1 Current
From the first set on, a node **goes by** each succession it picks (§3.3) among those that replace a set it has come to, and comes to the set that one gives. What it comes to and no succession it goes by replaces is **current** there. A lower set is replaced by whole successions once each set is that it replaced itself, of those come to.

### 3.2 Rivals
Successions of one kind, whole or lower, that replace the same set are **rivals**. Rivals may come together again: one succession may replace what each gave, or one line end by giving the keys of another (§8 Giving way).

### 3.3 Which it picks
Of the rivals that replace a set, a node picks:
1. **behind F** (§6), only those with a line whose last succession was made by one who is in, where there are any. A **line** goes from a rival through successions, each replacing what the one before gave, to one that nothing replaces, and keys that several gave count as made by each of them;
2. of these, the ones in its trust set, where there are any;
3. else all.

It goes by a succession only where it picks it at each set, of those it has come to, that this one replaces.

- The **trust set** (spec/validity.md §5.1) holds, beside takings, the successions a node goes by at the end of each batch, and no others. So of rivals a node goes by what it had first, and by both where they came in one batch.
- Where things have roles on each other, 1 may turn on itself: a rival left out by it a second time within one batch stays out until the next.

### 3.4 Forks of keys
Rivals come together where all their lines end with the same keys. Until then they are a **fork** of F's keys. A node reports it, and its user may choose (spec/validity.md §5.2): the node then goes by the chosen succession in place of its rivals. A fork of the keys makes nothing pending by itself (§5.3).

## 4. Authored
A commit names one author, an actor F, and is signed with one or more keys of F.

### 4.1 Signing
A node signs with the key of the lowest level that will do, of **each** current set of F that it holds, those of rivals it does not go by among them. That is at least write: a key for read signs no commit.

### 4.2 The rule
A commit is **authored at level l**, for a thing T it writes, where it **passes** the first set of F at l. It passes a set X where it is signed with a key of level l or above of X or of a set that came of X, and
- where the node goes by no succession replacing X, it is signed with such a key of X itself;
- else, for each succession S that the node goes by and that replaces X, one of these holds:
  - **in time**: it is signed with such a key of X itself or, where S is whole, of a lower set that S replaces with X; the node received it at an earlier millisecond than S, and by the `ts` of S, both by its wall clock, or S does not take it by its date (below);
  - a **word** for it against S stands, at level l (§5), and its keys are of no set that came by S, where l is admin by whole successions alone;
  - it passes the set S gives.

A lower succession is not asked about where l is admin; where the commit is signed with the admin key of X; or where whole successions that the node goes by replaced X (§3.1), and none that replaces a whole set that X is or came of names it. The keys it gave stay keys of sets that came of X. Where the node goes by several rivals, a commit so needs a key of each.

- Each part of a commit is judged so on its own thing, as words are.
- A part counts for no more than the highest level it is authored at (spec/validity.md §1.3). One authored at none that it needs is **unauthored**.
- When each commit came is kept with it, for as long as it is held.
- **What a date takes**: what a commit c of F does on T and a node received before S but after S's `ts`, S takes by a **taking** of F's on T (spec/validity.md §1.1). There is one for each T and each need: what c's part needs of F's grant on T, in each way it may stand, but any role for a self-revoke. A word of F's for another commit of F's (§5.2) needs none there itself: it is taken by what takes that which it speaks for, each such part by itself. It
  - rests on F's grant on T, and needs that of it. It is F's at every level;
  - is ordered by S's key, (`ts`, F, ID of S);
  - stands, falls, waits on others and is trusted as any act (spec/validity.md §1.4, §1.5). A list or a word on T that names S speaks for it. Nothing else of S is judged on T.

### 4.3 What an unauthored one is
- It is **hidden**: it counts for nothing, as if not held. It is not dropped for that. It counts from when it becomes authored.
- A node that goes by a succession takes no content commit signed with replaced keys alone, unless with a word that stands for it, or where, behind the author, it would speak for it: it acts as the author, and who wrote it is in (§5.4). It counts from its word on. A role commit it takes as spec/validity.md §1.9 says, whatever became of the keys.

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
  - W's author had the role l on T just before W, by a grant that stands, and no lowering since struck that, but one against which a word for c stands. For a grant write, a vouch or a purge the role is admin, whatever l is. For a self-revoke this is not enough.
- **No word holds itself up**: what stands by words is the least set for which these rules hold.

### 5.3 Hidden role commits
- A hidden role commit of T that could have applied (spec/validity.md §1.9) **may matter** while each word it lacks is against a succession that no admin of T has spoken against there: no commit on T whose author has admin on it has a word, for whatever, that stands against that one.
- It **matters** where, were all that may matter read as authored, an act on T would stand or fall otherwise, one of its own among them.
- A node that has not read T holds T **pending** (spec/validity.md §5.4) while one matters. Its user may choose: to take one as authored, or to read T without them.
- One that has read T, at the end of a batch before, keeps its reading. So does a blind store always: a hidden role commit gives nobody anything there.

### 5.4 Words written unasked
After each batch, and before it replaces any keys, a node writes on T all the words it has to say there. It has one to say for a commit c of an actor F, against a succession S of F that it holds, whether or not it goes by S, where c does not pass S without it, the vouch itself does, the word would stand (§5.2) and none does, and
- the node counts c, and received it before S, and by the `ts` of S or, going by S, where, read with nothing trusted (spec/validity.md §5.3), S surely takes none of it by its date. So a node says nothing for what it counts by its side of a fork alone; or
- the node wrote c itself, or is behind F and who wrote c is in (§6), whenever it came; but where S is on a line that has not come together with the one the node goes by (§3.4), only if c came before S.

Commits that it has the same to say of go in one vouch, others in others.

## 6. Who wrote it
- **Behind an actor F** are those with a role on the thing whose actor F is (§7).
- **Second signature**: beside the one by F's keys a commit, and what a succession tells (§7), carries another, by the actor G through which its writer has its role on the thing A behind F, made as for a commit on A, and sealed under A's read key. Where G has a thing behind it, that one carries another in turn, and so on in to an actor with none. So whoever is behind an actor knows who wrote, one step in. A commit signed by an actor with nothing behind it has none.
- Who wrote c **is in**, at a node behind F, where
  - G has the role on A, by the grants there, that acting at the level of c takes; and
  - the keys of G that signed are current there or, where the node is behind G, who wrote it there is in.
- Its sealed bytes are fixed by the header (spec/commits.md §1). A copy of a commit whose bytes are absent or do not match is bad input. One that whoever is behind F opens and finds false is by nobody who is in.

## 7. The actor of a thing
- An admin of a thing A gives it an actor: it mints an actor F for A (§1), and writes F's ID with the 32 bytes to A's `actor.0`. An entry whose bytes and A's tid do not hash to the `of` of F's record, or whose F is fixed, is no actor of A. A thing starts with none, and may be given one at any time. A grant meant for those with a role on A names F.
- **Named again**: where no entry naming F stands under a key of A of a floor (spec/keys.md §8) at least that of A's newest current key, an admin of A that holds one writes it again under that key, as who was let in without history opens none before it.
- **Several**: admins may do so apart. A then has each of these actors, and all below holds for each.
- **Seeds**: every key of F has a seed. It stands on A, sealed to each actor that is **to have it**: each with the role of its level or above on A, but the public, that has a current key of that level with a valid KEM key (spec/crypto.md §1), and is not left out (below). It is sealed to that one's current keys of the level, all together.
- A seal of a seed counts only from an actor with the role of that seed's level on A.
- Whoever opens a seed checks it against F's key unit. One that does not give a key of F is read as absent.
- **Told**: beside a succession of F goes a sealed and padded part that only those behind F open. The succession holds its hash, and counts, and is passed on, without it. It holds who made the succession (§6), and
  - the new seeds, each sealed to every actor that is to have it, as they stand on A; and
  - its **causes**: the role commits on A that made it due, whole.

  It is sealed under the newest read key of A that its author held from before the causes, and where there is no cause under A's newest read key. Whoever is behind F takes both from it as if they had come on A.
  - Whoever syncs F's key unit holds it with the succession while the set this one gives is current on some line (§3.1), and asks for it where it got the succession alone. After that nobody holds it: those behind F have it by A's own commits, and keep who made the succession. So one who syncs F alone sees how large what each current set was told with is, to a power of four.
  - A node behind F that lacks it does not take who made the succession to be out for that.
  - So a revoker whose succession reached an outsider alone, and who is then lost, leaves the new seeds to those behind. Where two in a row are lost so, one behind F who lacks the read key that the second told under opens no new seed. It holds no key of a current set, so it replaces nothing, and waits until somebody behind F, or a store of A, is up. What it writes meanwhile counts by the word it then speaks (§5.4).
- A node opens what is sealed to it, in a cause too, whether or not the commit it came in pends: opening decides nothing.
- **Left out**: a seed of a key k is sealed to no actor G one of whose current keys, of whatever level, leads back to a key that k replaced, or that one before it replaced, or to another that comes with k. A key **leads back** to each key that its own seed is sealed to, and to all that these lead back to, by what a node behind them holds. One behind G that holds no seal of a current key of G takes that key to lead back. The seal is added once it does not.
- Whoever holds a seed adds the seals to those that are to have it and lack one, but none of a key that is due (§8), and, while a cause of the succession that gave the key is not held, none to an actor it left out.
- The seeds of F's earlier read keys stand under A's read key and go with its history (spec/keys.md §7).

## 8. Replacing keys
- **Due**: a key of F that is current on some line is due, at a node behind F that may replace it, where
  - its seed is sealed, on A, by a seal that counts, to a key that is current on no line, or to an actor without the role of its level there;
  - of the sets that have it and are current on some line, none is the first or was made by one who is in (§6); or
  - the node acts through an actor that is to have its seed (§7), and does not open it.

  Rivals alone make nothing due.
- **Who**: a node that holds the admin key of a set in which a key is due, or of the one that came of, on the line it goes by, makes a whole succession. One that holds the write key alone, or that of a lower set on another line, makes a lower one.
- **What**: it names each set current on some line that its writer holds the key of, those of rivals it does not go by among them, and so replaces them all. New seeds are random, and sealed on A to the actors that have the role.
- **When**: whoever revokes or lowers on A at once: F's keys, then those of each actor that these make due and that it may replace. Anyone else after a complete pass (spec/sync-status.md §1), where it is still due.
- **Giving way**: whoever made a set that is current on a line, and is not in any more, replaces it alone, by the keys of the current set that it goes by, where these are others. The next succession of those still in replaces both. It does so where it goes by one only. So those who had its line first come to the keys of those still in.
- Words come first (§5.4), then keys.
- **Rest**: a node by itself comes to a point where it has nothing due that it may replace and no seal to add, whatever roles things have on each other.

## 9. Closing
A closing succession leaves F no current key. What was authored stays so by §4. That is all by which an actor ends. Those behind A close its actors when A is destroyed or expires. Its rivals are a fork as any.
