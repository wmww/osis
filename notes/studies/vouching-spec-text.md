# Vouching as spec text
> Summary: Study, not the spec: spec/validity.md §1.4 to §1.8 and §2.1 to §2.3 as they would read with vouches (notes/studies/vouching.md), no `until`, and the general clause for loops in place of the withdrawal. Shows how far grants and content become one rule, and what keeps them apart.

## Text

### 1.4 What stands
> **An act stands if each grant it rests on was given by a standing act earlier than it, and no standing act since then strikes it. What this leaves open goes round in a loop, and that loop is a fork.**

A delta of content is an act too. It needs write of each grant it rests on, admin for an admin-only aspect (AK marker `^`), and gives and takes nothing. It comes before every role act of its `ts`.
- **Given**: by a giving on the grant whose value meets the act's need. A record grant (spec/permissions.md §1.3) is given admin before every part.
- **Strikes** the act, for a grant it rests on, since that was given:
  - an earlier taking on the grant whose value does not meet the need;
  - a later lowering on the grant whose value does not meet the need, unless a word for the act against that lowering stands (§1.7);
  - for a self-revoke, every later lowering of the grant it lowers, whatever that leaves, unless such a word stands.
- **Close**: the close of a thing (spec/permissions.md §1.5), by a closing part that stands or by its record, strikes every act of a greater `ts` that rests on a grant the thing holds, also on one given since.
- **Making**: a grant a thing holds gives nothing to an act with no earlier making of that thing that could have applied (§1.9).
- A part that could not have applied (§1.9) is read as not held.

### 1.5 Loops
Acts and words are **settled** in any order: as standing, once each grant it rests on has a standing giver and all that would strike it since has fallen; as fallen, once every giver of one of them has fallen or has a standing strike since. The condition of a may-grant grant settles it alike. When nothing more settles, the others are **undecided**.
- An undecided act **waits on** each undecided act or word that could still give it a grant, strike it, answer a strike, or meet its condition. A **loop** is a set of undecided acts each waiting, directly or through others of it, on every other, and none on an undecided act outside it.
- Each loop is worked out by itself:
  1. Each taking in it that falls even with no other undecided act striking anything or failing a condition falls: it takes away its own ground.
  2. Where there is none, of the takings in it that the node trusts (§5.1): all stand, where trust is **at rest** there; else the greatest set of them that **defends itself**. (Both as defined today.)
  3. Where none stands so, each taking falls that would fall by settling both if it were read as standing and if it were read as fallen: no side holds it.
  4. Where there is none, it is an **open fork** (§5): its acts, and all that wait on them, stay undecided.
- After 1, 2 or 3, settling goes on, until every loop left is an open fork. An undecided act counts for nothing in a reading.

### 1.6 The role timeline
- A grant **gives** role r, or **lets grant** it, at a point where a standing giving on it earlier than the point, or the record grant, does, no standing taking since leaves less, and the thing holding it has a making before the point and no close before its `ts`.
- The **role timeline** is what every grant gives at every point. A thing's **grants**, unless a point is named, are read at its end.
- The grant write **in force** at a point is the last earlier one on its grant of which an act stands. A grant's `floor`, `retain` and `keys` are those of the last standing giving on it.

### 1.7 Words
A **word** says of an act that one lowering does not strike it. A lowering's **list** gives one for each act of each commit it names. A **vouch** gives one, against one lowering, for each act it names on the vouch's own thing.
- A vouch is made after the lowering, and needs of its own path what the act it is for needs. A word of a list stands where its lowering does.
- **For a grant-class act or a purge request**, a word falls to a later lowering of its writer against which no word for that act stands. For other content, a vouch stands as an act does, and a list's word for good.
- A vouch for grant-class acts is a role commit, in the open. A vouch for content is an entry of `addenda.0` that its delta creates, sealed as content is, and counts while its body is held.
- No vouch gives a word for a vouch for content, or for a snapshot.

A role commit with lowerings carries one list for all of them: every commit resting on a grant they lower that its writer's node had **received** by its `ts`, and those that these name by lists and vouches and it had received. (Received, own cover, bound and chunks as today.)

### 1.8 Who gives a word
- A list names no commit whose acts all fell in its writer's reading, but a self-revoke that stands as an end. On each grant its own path rests on, it names no standing taking, and no close, that would strike the lowering were it named. Every other commit it had received it names.
- **Unasked**, a node vouches for what it had received before a lowering, by the lowering's `ts` and before it received the lowering, where no word for it stands and it would stand by this one. One commit for each thing and kind of vouch.
- It leaves out what a list leaves out. Of takings it vouches for all it had or for none: for none where, with them, its own words or the lowerings they are against would fall.

### 2.1 Content granted again
- A **cut** of path P below r is a standing lowering on a hop of P whose value gives below r.
- A delta that a later cut's list names, on a hop that gave r just before that cut, is struck by no act on the hop earlier than the cut: its writer read the delta valid by a re-grant.
- A path re-granted (§2.5) makes its deltas valid again. No grant-class act comes back so.

### 2.2 Admin-only aspects
- A writer that does not hold admin on N MUST NOT write one. A `retention^.0` delta (spec/history.md §3 The setting) is judged as any; no other delta's validity depends on it.

## What it shows
Today the same sections, with §2.4 and without what `until` needs, are about 2,200 words. This text is about 1,700 once what it cites as today's (at rest, defends itself, received, own cover, the bound) is written out. The first sentence, what strikes and the word are one rule for both, and read at one go. §1.5 does not, and vouching neither causes nor helps that.

 These keep content and grants apart, none of them from vouching:
- **A list's word for content does not fall.** A list names every commit ever received, so each later revoke would name them all again. This is the price of lists of commit IDs (notes/revoking.md, List encoding). A purge request goes with the grants instead: one that a friend's list keeps for good can be held back, and destroys an aspect whenever it comes out (roles-model `a_purge_kept_back_counts_where_lists_keep_content_for_good`).
- **Two forms of vouch**, as roles are read without keys and content is not.
- **A path granted again** gives content back and no act.
- **Snapshots** speak for writes whose commits are gone.
