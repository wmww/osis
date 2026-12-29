# Simpler rules for successions, words and leaves
> Summary: Study, not a design: text proposed for spec/actors.md §2 to §4.2 by which a node goes by what its ends came of; what came in time counts until the succession is answered; a leave is a lowering by oneself, with a list. What each settles, what goes, what was modelled, what is open.

Each of A and C stands by itself. B rests on A.

## A. Keys: the text
In place of spec/actors.md §2, §3 and §4.2.

### 2. Successions
A **succession** is a role commit on an actor F with something behind it, that gives new keys. It names the sets it **replaces**, by the commit IDs of the successions that gave them, the first by F's tid and 8 zero bytes. It is signed with a key of each.
- **Whole**: replaces whole sets, by their admin keys, and gives all three keys. The write and read keys that came of these go too. Of the successions that gave them it names those its author goes by.
- **Lower**: replaces the write and read keys of sets, by their write keys, and gives both. All these sets came of one whole set, or are it.
- **Read alone**: replaces the read keys of sets with one write key, by that key, and gives a read key. No commit is signed at read, so §4.2 never asks about it.
- **Closing** (§9): a whole one that gives no keys. **Handing over** (§8): one that names, in place of keys, a set already there.

It says which of the sets it names it **puts out**: those that came by who is out (§6). At least one it does not.

One that names what it may not, or lacks a signature, counts for nothing. While what it names is not held it waits. Nothing else is asked of it: not its date, a word, a grant or another succession.

### 3. The keys a node goes by
From the first set a node goes on to what is given by those that replace the set it is at: by whole ones where there are any, else lower ones. Of several, which are **rivals**, it picks
1. behind F, those from which a way leads to an end made by who is in, where there are any;
2. of these, the ones in its trust set, where there are any;
3. else all.

Each pick is made at one set, whatever was picked at another. From one that hands over it goes on at the set named, unless that leads back.

A set that nothing replaces is an **end**. Those the node comes to are **current**. It **goes by** the successions that gave them, by those that gave the sets these replaced and did not put out, and so on back. Its trust set holds these (spec/validity.md §5.1).

Several ends, come to or not, are a **fork** of F's keys. A node reports it and its user may choose. It makes nothing pending by itself.

### 4.2 Authored
A commit c of F is **authored at level l** where it passes at each end the node comes to. At an end only the sets it came of count, by what the node goes by, itself among them. Of these take the last ones that c has a key of for l: signed with a key of l or above.
- It passes where one of them is the end, or is replaced by nothing c is asked about.
- Else for each succession S that replaces one of them c was **in time** or a **word** for it against S stands (§5).
- Where c has a key of none of them, but of a set that came of one, only words count, against what replaces that one. So it is with a lower set that a whole succession took without naming it.
- c is not asked about lower ones where l is admin or it is signed with an admin key.
- **In time**: the node received c at an earlier millisecond than S, and by the `ts` of S, or S does not take c by its date. What a date takes: as today, one taking for each such S, thing and need.

### Writers (§5.4, §8)
- A node names each end whose key it holds, and no set that is none.
- One who holds write keys alone makes a lower succession in each whole set that is due and came by who is in.
- Two ends by people who are in: who made the later one (by `ts`, then ID) replaces both.
- Words are said against what a node goes by, and no other succession. While an end stands that the node does not come to, it says nothing for what is signed with the keys of that alone: each side would speak for the other's words without end.
- **Handing over**: who made an end and is out names the end of those still in, where that is one, for the case that none of them holds a key of its own. That is so where each cut the other off and one left.

## B. Answered: the text
- A succession S is **answered** on T for a role where a word against S stands there by an author with that role, both as the node reads and as it would with nothing counted for having come in time.
- What came in time against S counts for that until S is answered, for the role that §5.2 asks of a word for it. Then words alone count.
- A node says in the same batch what it has to say (§5.4), also for what counted until then. It speaks as an actor whose word answers, where it has one.
- An admin of T that holds hidden role commits of F's there and has nothing to say for them answers by a word that names nothing, where nobody has.
- **Two camps**: a word against S that stands by one only of these two readings. Or, for who has not read T, a word for something hidden, by who would be an admin there were that authored. Then S is not answered. Who has not read T holds it pending (§5.3), who has keeps its reading and is told, as of any fork that trust settled.
- A thing **has been read** where, at the end of a batch before, the node had read or above there by its own reading.

## C. Leaves: the text
In spec/validity.md §1.1, §1.3, §1.4, §1.8.
- A self-revoke carries a list, as any lowering. It strikes what its author did on T, whatever date that has, unless its list or a word speaks for it, and only what the grant it lowers still gave the role for. Its list speaks for what is dated after the leave as well.
- Two leaves of one grant with equal lists do not strike each other.
- So one below admin strikes no act, and what it gave others stands, whatever the dates.
- A may-grant grant has no condition: it raises. A grant gives the most of what stands on it since the last taking.
- **Giving way**: a leave dated now, whose list lacks the party's own takings in the fork.

## What each settles
| issue | by |
|---|---|
| a-join-not-gone-by-leaves-a-set-behind | A: a pick at each set alone, and back from the end |
| readers-keys-cost-words | A: read alone; no words against rivals |
| kept-where-had-in-time-alone, first story | B |
| the same, second story | A: once two lines are joined both are asked about, at every node |
| who-left-revokes-dated-before-its-leave | C: the revoke is not on the leave's list |
| what-a-links-text-still-takes | C: a leave below admin strikes no act; no condition |
| a-revoked-founder-speaks-to-who-comes-after | B: two camps |
| a-thing-counts-as-read-too-early | B, last line; who was let in by the founder too is told, not asked |

**Needless then**: whole ones "with all that came of it", "comes of", "takes in", picked at each set, coming together by equal keys, passing set by set (A); a self-revoke as a kind of its own in §1.4, the may-grant condition with its third act, dates below what one holds (C). In code: `Family`, `Walk`, `End`, `names`, `top` and `trunk` of core/perm/src/unit.rs. Words: §2, §3 and §4.2 are 642 against 1,177 today, read alone and handing over in them.

## A week's work beside a rival
Ann and Ben replace F's keys apart, A then B. Cat writes with B's keys for a week. D joins both.
- **Who had B first, or A first, and had the week's work before D**: it counts, with no word, as D replaced the set it has a key of.
- **Who comes new**: needs one word against D for all of it, as for any old work. No more than today.
- **Old work, by the first keys**: is asked about A and about B, at every node. Who went by one alone says its words against the other when D comes. Lost is what came between the two dates and whose writer is out: today it stays with who had B first alone.
- **Ben is out**: D puts B out. The week's work is hidden from D on, also where it had come in time, until Cat or somebody behind F who has it says that Cat is in. What Ben alone wrote falls. This is the price of not letting in what a hostile rival wrote, if it shares its key.
- **Before D**, who meets A and B at once asks a key of both. New work signed with one is hidden there, as today. A writer beside both signs with two keys and makes two successions.

## The hostile side
- **Who holds replaced keys** makes rivals alone, wherever it puts out or joins what: a node that had the honest one stays, and one new sees two ends.
- **A name that ends no line** adds a rival at that set. Nothing is refused for it: an honest writer that has not heard does the same.
- **Who is in and admin** may put out an honest line. It may as well replace the keys by a date, or purge.
- **A writer that is in** may answer with a word that names little: text that only readers had, from people gone, is hidden. New with B.
- **Who left as admin with an empty list** takes along whom it let in: it could have revoked them.
- **Who was once admin** and has a friend can make two camps, so whoever comes new is asked.

- **Who left as admin and signs a second leave**, dated back, with another list: a fork for who comes new. Who had the first stays.

## What it does not promise
- **Replaced keys give nothing**, where whoever made a whole succession had not heard of a lower one: what the old write key signed after that lower one, and somebody had before the whole one, counts from the whole one on, and a word of who had it so carries it to all. Today's rules do the same. Asking about every lower one held would let whoever has an old write key hide honest text by one dated back.
- **A text under a lower set that the next whole one did not name** is hidden until somebody who had it, with the role for it, or somebody behind F speaks.
- **Two honest leaves of one admin made apart, with lists that differ**, are a fork for who comes new, until an admin of T revokes that actor anew. A node vouches for one leave against the other only by the limit of spec/validity.md §1.8 (In time): without that, who left has an admin who was away vouch for a leave dated back, and takes along all it let in, with no fork.

- **Had in time stays**, for what somebody since out did on a line that is then put out: it falls also at who had it, and nobody may say so unasked (spec/actors.md §5.4). A word by hand of an admin of T stands.
- **An admin's lowering holds**: one lowered to read is raised again by whoever may add others up to write, by a link's text too. Today it has to leave first.
- **A snapshot of one who leaves**, where the leave's list lacks it, goes with all that it alone carries, as no vouch speaks for a snapshot (spec/validity.md §1.7). An honest leave made apart from the actor's other node does so. Today only a leave dated before the snapshot does.

## Open
Mends not in the text above. The first three are modelled (`World::mends`, `tests/attack.rs`).
1. **Handing over is undone by an old key.** Ann hands A over to B, B goes on to B2. Whoever has B's old admin key hands B over to A: "unless that leads back" then drops Ann's, and A is an end again. Mend: one is passed over only where every way on from the set it names leads back.
2. **Whoever writes T answers for all text of F's.** Mend: a word answers where its author is F with the role, or an admin of T.
3. **A revoked founder still ends the question** where no admin has yet said a word for the hidden grant. Mend: S is not answered either for who has not read T where, were what is hidden authored, a lowering by another than F would take down who answered.
4. **A friend who only writes behind F** holds up a rival whole set there, by a lower one on it. Mend, in pick 1: the end and the whole set it is of were both made by who is in.
5. **Read alone** has no place among rivals. It is to be picked as a lower one: put behind those, an old write key moves nodes off it.
6. **Two camps** reads as if one word that stands by one reading alone undid all others. One that stands by both answers, whatever others say, as in the model.
7. **Put out** is said of all that came by who is out, so also of a set on the line its author goes by. Only sets off that line are meant.
8. **A raise and `floor`**: a grant's `floor` is that of the last giving on it (spec/validity.md §1.6), so with no condition a link's text can take earlier history from who is in already. Mend: a raise changes no `floor`.
9. **Snapshots of who leaves**: a writer that had one in time writes a snapshot of its own before it takes the leave in.

## Modelled
core/test/roles-model, `tests/names.rs`, `dated.rs` (`study`), `settle.rs`, `attack.rs` (stories by hand).

**Which sets a node goes by** (`names.rs`): three people replace and join apart, one joins all, then somebody with replaced keys makes things up. Wrong, of 60,000 runs without lower successions and 60,000 with: today 373 and 109; "a set is current only where nothing gone by replaces it or came of it" 35 and 26; "with one a node goes by all that it came of" 2 and 0 (1 and 0 of 100,000 where writers name ends alone); A none, of 100,000 each, before "puts out" was added, and none of 20,000 each with it.

**One thing, whoever is revoked, has left or holds a link's text makes up anything** (`dated.rs`, `study`), 20,000 runs of each of seven kinds: none wrong. Today's rules on 8,000 of each: 262 for a link's text, 430 for who left.

**People behind actors** (`settle.rs`), four at most, two actors, one behind the other: revokes, grants, leaves and texts made apart, then all hear all, and one comes new. Forks that were shown are left out.

| rules | runs | wrong |
|---|---|---|
| the study | 6,000: a third with one gone for good, a third with a loop | none but 2, which never rest beside a fork, with a loop |
| today's, as this model has them | 1,800 | 12, and 23 that never rest beside a fork |
| the study without B | 1,800 | 13 |
| the study, no words | 1,800 | 106 |
| nobody hands over | 1,800 | none, but 53 forks are left open against 39 |
| nobody replaces two ends of people who are in | 1,800 | none, but 53 forks are left open against 39 |

**Somebody revoked makes things up after each honest step**, now and then sharing its keys: 1,060 runs, none moved a node or counted. No control failed in that form. What fails without "puts out" was checked by hand alone (`a_week(false)`: what a rival wrote comes to count where it did not).

**Shown by no run**: that an answer which names nothing is needed. Turned off, nothing went wrong, as every thing here has something of its actor's to speak for. It rests on paper.

By hand: the week (`what_was_written_beside_a_rival_stays`), giving way (`who_leaves_without_its_revoke_gives_way`), two camps and a leave made up by who was put out (`two_camps_ask_who_comes_new`).

**Not modelled**: read alone, blind stores, grants signed at the level that deputizing asks, snapshots, limits, causes and `told`. A hostile party with a friend still in.
