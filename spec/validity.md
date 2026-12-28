# Validity
> Summary: How a node judges which of the parts it holds count: how it goes; which grants and revokes stand, each by its reasons, and the loops that are forks; the role timeline; words, by which what was received in time stays; content and snapshots by the same rule; the evidence of a commit; trust, choosing a side, and what a node does beside an open fork.

**Principle:** a part stands by its reasons: what it rests on was given by something that stands, and nothing that stands has taken it away.

## Properties
- **Determined**: which parts count at a node is a function of the commits it holds and its trust set (§5.1), whatever order they came in.
- **Stated path**: a part is judged along the path its commit states (spec/permissions.md §1.4), and judging needs no key.
- **What had been received stands, what nobody had falls**: a lowering of a grant takes what was done by the grant and needs more than is left, whatever its date, but for what a valid snapshot carries (§2.4) and what somebody had received by then and says so (§1.7): the lowering's writer, a remaining admin or, for content, a remaining writer. Each of several lowerings of one grant asks for itself.
- **No date decides between admins**: where revokes take away each other's ground, in a loop of any length, that is a fork (§5), and it is shown. Where none does, there is no fork.
- **A revoked party gains nothing**: at a node where its revoke stands, whatever it makes up by the grant it lost changes no reading, however many revoked parties work together. That holds after any later batch (§5.1) too, while a standing revoke still takes it down. All it can do is leave a fork open. Beside a user's choice that cannot defend itself (§1.5) this holds of the reading at that point alone.
- **A side is local**: a node's side in a fork changes nothing outside what the forked thing reaches (§5).

## How it goes
1. Every grant, revoke and write rests on the grants of its path. It stands where each was given by something that stands, and nothing standing has struck it since (§1.4).
2. A date is only a claim, so a revoke strikes also what is dated before it. What its writer had received its **list** names, and that stays. What others still in had received they **vouch** for (§1.7, §1.8).
3. Revokes may take away each other's ground, in a loop, and then nothing signed says which stands. That is a **fork** (§1.5). A node that was on a side when the others came stays there. One that was on none holds the thing **pending** until its user chooses (§5). An admin of one side can end the fork for everybody by revoking a party of the other, and a party can by leaving (§1.8).
4. Content is judged by the same rule (§2).

## 1. Grants and revokes

### 1.1 Terms
- **Grant-class parts**: grant writes (spec/permissions.md §2) and closing parts (spec/permissions.md §1.5). Any other role part is judged as content (§2), by the role it needs: admin for `actor.0` written true, write for `vouches.0`, and for `keys.0` and `secrets.0` as spec/keys.md §1 says.
- A grant write is **on** the grant (actor, target) it writes.
- **Act**: what a grant-class part gives, or what it takes. A part that does both is two acts. Each act is judged alone, whatever becomes of the others of its commit.
  - A **giving**: a grant write, no self-revoke (spec/permissions.md §2.3), whose value gives a role.
  - A **taking**: a lowering, a self-revoke or a closing part.
- **Lowering**: a grant write, no self-revoke, that leaves less than admin, in a commit with a list (§1.7). Without a list it takes nothing.
- **Rests on**: a part rests on each grant of its path, the key hop first (spec/permissions.md §1.4); a self-revoke also on the grant it lowers.

### 1.2 Order
Grant-class parts are ordered by their **key**, (`ts`, thing signed as, commit ID): **earlier** and **later** mean this order. The parts of one commit are neither to each other: none gives to, or strikes, another.

### 1.3 Needs
What an act needs of each grant it rests on:
- a giving, that it let grant the role given (spec/permissions.md §2.2);
- a taking, that it give admin; but a self-revoke, of the grant it lowers, that it give more than the write leaves: a higher role, or more that it lets grant.

A giving below admin is a **may-grant grant** where it does not stand as an admin's word: its own lowering does not stand or, with no list, an act needing admin in its place would not. It then stands only where the grant it is on also gives nothing (§1.6) just before it. That is its **condition**.

### 1.4 What stands
> **An act stands if each grant it rests on was given by a standing act earlier than it, and no standing act since then strikes it. What this leaves open goes round in a loop, and that loop is a fork.**

- **Given**: by a giving on the grant whose value meets the act's need. A record grant (spec/permissions.md §1.3) is given admin before every part.
- **Strikes** the act, for a grant it rests on, since that was given:
  - an earlier taking on the grant whose own value is less than the need;
  - a later lowering on the grant that leaves less than the need, unless a word for the act against it stands (§1.7);
  - for the grant a self-revoke lowers, every later lowering, whatever it leaves, unless such a word stands.
- **Close**: the close of a thing (spec/permissions.md §1.5) strikes every act whose `ts` is after it that rests on a grant the thing holds, one given since included. It strikes nothing else.
- **Making**: a grant a thing holds gives nothing to an act with no earlier making of that thing that could have applied (§1.9). The making need not stand.
- A part that could not have applied (§1.9) is read as not held.

### 1.5 Loops
Acts are **settled** by their reasons, in any order:
- as standing, once each grant an act rests on has a standing giver, and all that would strike the act since then has fallen or is answered by a word that stands;
- as fallen, once every giver of one of those grants has fallen, or has a standing strike since that no word may answer; and where acts are held up by each other alone, all of them.

The condition of a may-grant grant settles it alike. When nothing more settles, the other acts are **undecided**.

An undecided act **waits on** each undecided act that may still turn it:
- one that would give it a grant it rests on, with no standing strike since;
- one that would strike it since such a giver or a standing one, unless a word that stands answers it; and, for each word that may answer it, one that the word's own path waits on in these ways. A list's word waits also so on each word that may keep its lowering from a later one, though another does already;
- while its condition is undecided, one that the condition waits on in the same way.

A **loop** is a set of undecided acts, each waiting, directly or through others of it, on every other, and none on an undecided act outside it. Each is worked out by itself, by the first of these that settles an act of it. Then settling goes on, until every loop left is an open fork.
1. **Own ground**: each taking falls that falls even with no other undecided act striking anything or failing a condition. Where the loop holds no taking, all of it falls.
2. **Trust**: of the takings in it that the node trusts (§5.1):
   - all stand, where trust is **at rest** there. That is asked with them read as standing, and settling gone on from there with nothing trusted: each taking that then stands in the loop, or strikes an act of it, or an act or word that such an act may stand by, directly or through others, must be trusted;
   - else the greatest set of them that **defends itself** stands, found by leaving out all that do not, until none is left out. Each of it stands even where
     - every act strikes and every condition fails, but those that the set, with what stands already, takes down or meets;
     - and nothing gives or speaks, but what stands already, that all the takings the node trusts, in the loop or not, would by themselves take down.
3. **No side**: each taking falls that would fall by settling both were it read as standing and were it read as fallen.
4. Else it is an **open fork** (§5): its acts, and all acts and words that wait on them, stay undecided, and count for nothing in the node's reading.

### 1.6 The role timeline
- A grant **gives** role r, or **lets grant** it, at a point (a key and its `ts`) where the record grant or a standing giving on it before the point does, and no standing taking on it between the two leaves less. It gives nothing before the making of the thing that holds it, nor after that thing's close (§1.4).
- The **role timeline** is what every grant gives at every point. What a thing's **grants** give, unless a point is named, is read at its end.
- A grant write or closing part **applies** where an act of it stands. The grant write **in force** at a point is the last before it on its grant that applies. A grant's `floor` and `keys` are those of the last standing giving on it.

### 1.7 Words
A **word** says that one lowering does not strike one act, or one piece of content.
- **Who gives them**:
  - **A lowering's list**, against each lowering of its commit, for each part of each commit it names.
  - **A vouch**: a role commit with a list, whose one part adds the commit ID of a lowering to `vouches.0` on a thing N (spec/data-model.md §9). It speaks against each lowering of that commit, of an earlier `ts`, for each part on N of each commit its list names, but for a vouch and a snapshot.
- **A vouch's word stands** where its writer had admin, for an act, or what the content needs, and no lowering since struck that, but one against which a word for the same act stands. It is judged at the start of the vouch's `ts` (§2.1), along the path the vouch states.
- **A list's word stands** where its lowering does, unless a later lowering would strike that one but for a word for it, and no word for the act stands against the later one.
- **For content but purge requests** less is asked. A list's word stands wherever its lowering does. A vouch's stands where its writer had what the content needs and each lowering since that struck that has a list naming the vouch.

What a lowering's list holds:
- **All that rests on what it lowers**: for each grant that the commit lowers, the commits resting on it that the writer's node A had received as of the commit's `ts`; and of what the lists of these name, the purge requests and the role commits but vouches that A had received by then. Out of these it leaves what §1.8 and the bound (below) say.
  - A commit rests on a grant when a part of it does: content, purge requests, vouches and snapshots among them. On a key hop (k, S) rests every commit k signed as S.
  - It names commits by ID, never by counters, whether A still holds their bodies, dropped or compacted them, or cannot open a path of theirs (spec/wire.md §4 `Split`).
- **Received**: A decrypted the commit's header and verified its signature, whether or not it holds or applies its deltas. Relaying is not receiving. A commit forgotten at A (spec/history.md §12) is not received, nor is an ephemeral one that A forgot or has restarted since (spec/sync-compaction.md §2).
- The list MUST NOT hold a commit A had not received by then.
- **A commit with a list** makes lowerings alone, or is a vouch. A grant or raise goes in a commit of its own, and no other commit carries a list. This is the writer's rule: a receiver refuses only the lists that spec/commits.md §4 Header faults does.
- **Own cover**: a commit A no longer holds cannot be listed. So before the lowering, A writes a snapshot of each aspect in whose state a live write of a commit it would list stands only through a cover, as A forgot the commit or never received it. The snapshot is of A's whole state, marked as its **own cover** (spec/wire.md §4 field 12, bit 0), stamped before the lowering and named by its list. An aspect A may not snapshot gets none.
- **Bound**: where the list would pass `MAX_LIST_BYTES`, A leaves out as few as fit: first the content commits it received last, then the purge requests it received last. Its own vouches name these instead (§1.8), one for as many as fit. A list over the bound without them is refused.

### 1.8 What a writer names
Every node reads a word as written. What it names is its writer's choice, which no reader checks.
- **What fell stays out**: a lowering's list names no commit that holds acts, all of them fallen in its writer's reading, but for a self-revoke that stands as an end (spec/commits.md §2 Basis). So what fell there falls everywhere, and an admin on one side of a fork who revokes a party of the other ends the fork at every node.
- **What strikes it stays out**: of each grant the lowering's own path rests on, the list names no standing taking later than the last standing giving of admin, and no standing close of the grant's actor. Kept by the list, these would strike the lowering itself.
- It names every other act its writer had received, a lowering of its own ground that a later grant stands over among them.
- A lowering is stamped at once, with what its writer had received. A client that wants to keep more MAY first sync, for as long as it chooses, the units of the things the lowered grant gave write on.
- **Unasked**, on each thing N of its node closure (spec/sync-set.md §2 Writing), a node vouches against a lowering R for all on N that it had received in time, and that a list would name by the rules above and R's does not. R's own writer does so too, for what the bound left out.
  - **In time**: by R's `ts`, and at an earlier millisecond than the node received R, both by its wall clock.
  - **When**: whenever some of it would stand by the vouch and no word for that stands, whatever brought this up: R applying, a role held again, a switched side, a word that fell. It writes one vouch on N against R.
  - **Not** against a lowering of a grant that its own path rests on: who is let in again brings back nothing of their own.
  - **Not** what would open a fork, or take down the vouch or R: where all of it would, it vouches for no taking, and where the rest still would, for nothing.
- **Giving way**: a party of a fork may stamp a self-revoke before its own takings there, on the grant that they rest on and another took. No side can then hold them, so they fall at every node (§1.5, 3). It writes one only where they then fall with nothing trusted: else its side is left undecided, and the fork stays.

### 1.9 What could have applied
What a node takes and holds of role commits, and whom a thing reaches (spec/sync-judgement.md §2), goes by what its author could once do, whatever became of that. So it is the same on every side, and holding more only adds to it.
- A part of a role commit **could have applied** where it is well formed (spec/permissions.md §1.4) and, for each grant it rests on:
  - the grant is a record grant, or has a held grant write whose value alone meets what the part needs of it;
  - and where a thing holds the grant, that thing has a held making.

  Each such write and making is earlier than the part, and could itself have applied. Nothing else is read: no list, lowering, close, clock or side, nor whether a grant stands already.
- What a part **needs** is the least that one of its acts does (§1.3), and admin for a grant write that has none. Any other part needs the role it is judged by as content (§1.1), but `created.0`, `keys.0` and `secrets.0` always write.
- A grant part that waits for pages, or for its commit's list, needs what the least of grant writes does: that each grant of its path once gave some role. So a role commit of one who never had a grant is refused without them. One whose aspect list goes by link waits for it.

## 2. Content
Content is judged as an act is (§1.4), by the role it needs. Snapshots have a rule of their own besides (§2.4).

### 2.1 Cuts and answers
- **Position**: content is judged at the start of its commit's `ts`: later than every grant-class part of an earlier `ts`, and earlier than every one of that `ts`. That position is its **key**.
- A delta needs a role r, write or admin (§2.2), of each grant of its path. It is **valid** where it is well formed, each of these was given r by a standing giving earlier than it, and nothing standing since strikes it, both as for an act. A `created.0` delta is always valid.
- A **cut** of a delta is a standing lowering, later than it, that leaves a grant of its path less than r. It makes the delta invalid unless a word for the delta against that cut stands (§1.7).

### 2.2 Admin-only aspects
A delta of an **admin-only** aspect (AK marker `^`, spec/data-model.md §2) needs admin, any other write. Every node tells it from the AK alone, on an ephemeral part and in a snapshot too.

### 2.3 Granted again
A grant given again counts from then on. It brings back nothing that fell before it: neither what a cut struck nor what was written while the path gave nothing.

### 2.4 Snapshots
- A snapshot's delta of an aspect is judged as any delta of that aspect along the snapshot's path (§2.1).
- **Own cover**: a snapshot S marked as its writer's own cover (§1.7) is also valid where each grant of its path gave what S needs just before S, and a standing lowering R not earlier than S, signed as the same thing, has a list naming S. It then counts while R stands, whatever cuts its path later.
- A valid snapshot speaks for every write it carries: none is judged by the path of its own commit. An invalid one gives nothing: it joins nothing and covers nothing (spec/history.md §5).
- **Copies**: a list naming a snapshot that the node holds names also, on the snapshot's thing and aspect, the commits of which it holds a live write (spec/history.md §1). One not held names nothing but itself.
  - A write's **own commit** is the one of its session whose range holds its dot or, for a write in commit form, the one its source names.
  - Its writes join as any do (spec/crdt.md §4.1), also beside a write's own delta: a copy that differs from it is never compared with it.
  - A node says who made a write, and when, only from a commit it holds and verified.
- **A snapshot that turns invalid**, or whose body drops, gives nothing and speaks for nothing from then on. A body dropped as covered (spec/history.md §5, spec/sync-compaction.md §1) counts as never received (spec/history.md §10) once none of its **covers** carries it any more: the held valid snapshots that covered it when it dropped.
  - A cover carries it while it is held with its body, is valid and has lost no copy to a strip since (spec/history.md §8 Effect), or while it is itself dropped as covered under covers one of which carries it. A forgotten one (spec/history.md §12) does as the covers it dropped under do.
  - So what a cut snapshot alone carried is lost where no node still holds the bodies.

### 2.5 Ephemeral parts
A part of an ephemeral commit (spec/commits.md §2) is judged as the durable part of its kind, and lists name ephemeral commits as durable ones.

## 3. Evidence of a commit
A commit's evidence is what a node needs to judge its paths, a function of what the node holds now.
- **Evidence of a commit** for a thing T it writes, at a node: the least set of what the node holds that has
  - every grant write on each grant of the path it states for T, whatever its kind, validity or date, whole with its list;
  - every making and closing part of the actor of each such grant, and every vouch that names a commit in the set or this one;
  - the creation record of each thing of that path, and those up their record chains (record blobs, spec/wire.md §3; never a copy of the minting commit);
  - and the evidence of each part in the set, for the thing it writes.
- **Of a signature**: a stamp and a delete (spec/sync-store.md §4) each state a path, and the evidence of each is that of a commit stating it.
- **Where it is**: every thing of a path but the last is an actor, or was. So a node judging T has the evidence from T's grants and the permissions units T reaches (spec/sync-judgement.md §2).

## 4. Invalid deltas
An invalid delta influences nothing: every read is a function of the valid writes held, a sequence's order included (spec/crdt.md §6.1).
- A delta's writes count while it is valid. One that becomes invalid is un-merged (spec/crdt.md §4.6). Copies of its writes in held valid snapshots stay, as the snapshots' writes and with the payload they carry.
- One dot names one write: two commits of one session with overlapping ranges on one aspect are both invalid (spec/commits.md §4 Verification).
- **Role commits**: a node holds whole every role commit it took (spec/sync-store.md §3), whether or not a part of it stands, but for parts that are spent (spec/keys.md §9).

## 5. Forks
A **fork** is a loop that trust alone can settle (§1.5): people who cut each other off, none having seen the others. Nothing signed says who is right, so each node reads it by its own **trust set**. Sides are never merged, and none is picked for everyone.

### 5.1 Trust set
- The **trust set** is the takings a node trusts: what a grant write takes, never what it gives. It is the node's own. It is kept across restarts, and past the release of a taking's thing while the node holds its commit. Nothing on the wire carries it, and no other node shares it, one of the same account included.
- A **batch** is what a node takes in handling one input (a message received, a call, a timer). What fell due while a node was closed is a batch once it opens, after all it held. Neither `ts`, IDs nor arrival order orders anything within one.
- After each batch the node reads all it holds under the trust set it had before. The trust set then becomes the takings that stand in that reading, and no other. So a node's side of a fork is what it read before the fork reached it. It has none where both sides came in one batch, nor where what it read cannot defend itself against what came, as in a loop of three.
- **Own writes**: every commit a node writes unasked (vouches, rotations, re-seals, covers, snapshots) it writes on its reading after a batch.

### 5.2 Choosing
- A node reports each open fork, once per taking in it. It lists those it holds, and those its trust settled. For each taking it says who would hold a role were it chosen.
- A **choice** of its user names a taking of a fork, open or settled by trust. The node reads again: where that taking is in what would be an open fork, it stands, whatever strikes it, and settling goes on. The trust set then becomes the takings that stand (§5.1). Where no open fork held the taking, the node first stops trusting every taking of the forks its trust settled that hold it.
- **Its own**: the takings in a commit the node makes are chosen by making it, all as one choice. Its own are the commits it made, not those its key signed: one reaching it from outside is another party's.

### 5.3 On some side
What a node owes every side it reads from the rule worked out with nothing trusted, the **open reading**.
- An act that stands there stands on every side, and one that falls there on none, but on one a user chose that cannot defend itself (§1.5); an undecided one **may** stand.
- A grant **may** give r, and a content part **may** be valid, where it does with each undecided act read as helps it, at each place a rule reads the act: a giving as standing; a taking as fallen where it takes or strikes, but a lowering as standing where it answers an earlier act (§2.1) or upholds an own cover (§2.4). It **surely** does where it does with each read the other way. A path does by its grants; words (§1.7) are read so too.
- **Two and two**: acts that never stand together give nobody a role. A grant is **contested** where a record or a standing giving gives it, an undecided taking is on it, and an undecided taking rests on it; so is the close of a thing holding one, as if a grant of its own. On each side either one of the undecided takings on it stands, or none does. So what is asked **may** be only where, for each contested grant, it may in one of these two cases, asked whole there: a path all its grants together, a role by whole paths.
- Such a case is the open reading, settled on (§1.5) from what the case says, but:
  - a taking does not fall for being struck, as trust alone may hold it up (§1.5, 2). Only of two that strike each other, each whatever gives to the other, does one fall where the other stands;
  - a taking that strikes an act its own grants come from is not settled as standing, as it could have fallen for that;
  - where one of several takings stands, not known which, what each of them would fell falls, and what each of them would take is taken;
  - a case in which an act both stands and falls, or all those takings fall though one stands, is no side.
- This may still be wider than the sides are, and never narrower. A role read so from sides that differ in more than one contested grant is possible.
- A node judges by this a thing it keeps in a blind store (spec/sync-store.md §3 Readings), and which keys are spent (spec/keys.md §9).

### 5.4 Pending
- A node holds **pending** each thing it reads, by its reading or by what may be (§5.3), on which an act is undecided in its reading, and each thing on which a pending thing holds, or may hold, a role (its record grant among them); never its node root, nor the thing of a link it is redeeming (spec/links.md §2).
- It keeps a pending thing as one kept in a blind store (spec/sync-set.md §2), its role there the best it may have, and keeps its keys. It writes, rotates and re-seals nothing there, and every API read or write of it fails as pending, until no act that made it so is undecided.

### 5.5 Keys on a side
Every rule of spec/keys.md is read in the node's own reading. So each side has its own keys, of the forked thing and of all it reads (spec/keys.md §14), and a node that takes a side rotates as at any revoke it learns of. What came under another side's keys waits (spec/keys.md §10 Another side's). Nothing about keys or content feeds back into what stands.
