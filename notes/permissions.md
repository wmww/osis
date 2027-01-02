# Permissions
> Summary: Start here for actors, roles, grants and revokes: where the rules are (those of today and those to come), the few ideas they follow from, why grants, mint admins, the public, lists and vouches are as they are, and how things are shared and handed over.

## Where what is
- **The rules to come**: core/test/actor-model/README.md, and issues/design-pass.md with the steps to get there. osis-perm, and what of the engine, keys and sync hangs on it, is then deleted and built anew.
- **The rules of today**: spec/permissions.md, spec/actors.md, spec/validity.md, spec/keys.md. The code that carries them, and what of it not to build on: notes/perm.md.
- **What cannot be had**, and each rule that was tried and fell: notes/impossible.md. Read it before proposing a rule.
- **Why**: here; for keys notes/keys.md, for forks notes/forks.md, for links notes/links.md. Accounts and realms are made above core: notes/accounts.md, notes/tags.md.

## The ideas
**An actor is an identity that acts by keys and shows nothing else.** It is no thing: nothing is granted on it and nothing written to it. A grant on a thing names an actor. Who may act as that actor is said on the thing behind it, and seen by those with a role there and by nobody else. Neither the thing's tid nor the actor's ID leads to the other.

**A thing says what an actor may do on it, and nothing else says so.** What is behind the actor is no matter of the thing. So there is no role that an actor has through another, and no list of everybody who in the end can read a thing: who reads the grants sees actors. An app that wants to show people shows the actors, and the face that each gives itself.

**Two questions are asked of a commit, each by itself.** Whose is it? That goes by keys. Might its author make it? That goes by the grants on the thing written. So changing an actor's keys changes no role, and a revoke changes nobody's keys but those that it makes due.

**What a node may do comes from what it can sign.** Somebody with a role on the thing behind an actor holds that actor's keys up to the level of their role, and so can do what the actor may, up to that level. That is a fact about who holds which key, and not a rule that judges: outside, it is the actor that acts.

What follows:
- **A changing set of people is managed in one place** by giving a thing an actor and granting to that one. That thing's actors may have things behind them in turn, with no rule for it.
- **No kind of actor or thing is special in core** but for two. A freestanding actor, as a node's and a link's, keeps its keys for good: nobody honest replaces them, and whoever holds a link's text could, by an old date, and so throw out all who joined by it. So one sees that such an actor has nothing behind it. And the public cannot take its own grant away. An account, a profile, a realm and a home are made by a library. A node is an actor as any, which happens to be freestanding.
- **Core cannot ask who is behind an actor**, so no rule, warning or count in core may need to know.
- **Behind one actor all are its equals**: an edit or a purge as the author is anybody's who may write as it. A role of sync on the thing behind an actor does not let one act as it.
- **One commit writes as one actor** today. A write over things of two identities is refused (issues/multi-actor-commits.md).
- **What still shows** of an actor: that and when its keys changed, roughly how many have a role behind it, and which actors' keys change together (spec/actors.md, Opaque; issues/privacy.md).

## What is asked of it
From Tess:
1. **Who has a role behind an actor is seen only by those with a role there.** Others may see which actors have a role on a thing they sync, and that and when such an actor's keys changed.
2. **A revoke needs nobody else online.** Through actors it is to go as far as the revoker may take it, and the rest is best effort (vision/permissions.md, Indirect revocation).
3. **A revoked party ends as if it never had the role**, but for forks.
4. **Most forks made by honest people end with no user.**

Bearable: no grant to an actor known by its ID alone; forks caused by writers; a writer who locks out other writers until an admin acts; a cost for each actor; the network address as a clue.

## Roles and grants
- **Four roles, each with all that the one before gives**: sync, read, write, admin. Roles are on grants, never on references: a strong says that a thing belongs to a closure and gives nothing.
- **Sync has no secret**, so taking it away changes no key. Peers stop serving once they hear.
- **Everybody with a role sees the grants**, blind stores too, in the clear. Judging needs them.
- **Admins are equals.** Seniority is unintuitive, shows in every interface, and does not prevent forks (notes/impossible.md, Equal admins with nobody above them).
- **A role commit writes one thing.** Roles on several things are changed by several commits in one transaction, so that the readers of one never see what else was changed.
- **No snapshot of roles**: each role commit is held whole, and a node that starts to hold a thing judges them all. A snapshot of them saves little, as any later write may rest on any grant ever made.

**May-grant** (to become deputize, with three levels: issues/deputize.md) lets an actor that is no admin let others in, up to its own role. It only adds, and takes nothing. Without it those who join by a link would share one identity, or could put each other out. To let somebody add readers and no more: give a thing's actor read with the flag, and that person write on that thing. An actor's reader grants nobody anything, as a key for read signs no commit.

## Mint admins
The actor that a thing is minted with is an admin like any other, and may be revoked like any other.
- **It is fixed in the thing's record**, which the tid is the hash of. Any other way to let a node write the first grant without being an admin could be used again later, by an old date. So its grant needs no commit, and a million things minted with one admin cost nothing to judge.
- **What a thing was minted with is history.** No API call tells it. It decides which key the data key derives from, and that only until another actor is granted a role.

## The public
An actor whose keys everybody can work out, so anybody signs as it and nobody can tell who. It follows the rules of any actor but for one: a write by it on its own grant does nothing, or whoever comes by could take from all what a thing gives them. What granting it a role means, for whoever makes an app:
- **Sync or read**: everybody reads, and nobody can do anything to the thing. A revoke ends it for what is written from then on.
- **Write**: everybody writes, unnamed. Whoever comes by may change or purge what was written so, and delete at blind stores. A revoke keeps what somebody honest had by then.
- **May-grant**: everybody lets in whom they like. Each of these stays until revoked by itself.
- **Admin, or minted with it**: for good. An admin may revoke it, one that a stranger made included, but anybody can later sign, as the public, a revoke dated before that. Whoever hears both at once is then asked. The remedy is a new thing.
- **On a thing that has an actor**: everybody can act as that actor, up to the role given.

A node that reads a thing as the public alone passes it on to nobody else. So who serves a public thing has a grant of its own there. To show one on the web something has to hold the key and render it: a node that reads it as the public and serves HTML, or a link and a reader in the page. The actor that wrote it is public, for good; an actor made for publishing hides the person's.

## When a role ends
**What the revoker had received stands, and what nobody still in had falls.** A commit that comes late may be honest or made up after the revoke, and nothing in it tells which (notes/impossible.md). What does tell is that somebody who is still in had it before, or knows who wrote it.
- **A revoke's list** names, by ID, what its writer had received of the revoked party's commits. So a revoke needs nobody else online, and is stamped at once.
- **A vouch** is the same said later by others, for what the revoker had not heard of: nodes write it unasked. Whoever could do a thing now may say of an old commit that they had it, and gains nothing by lying but their name on it. Its word falls with the voucher's role, or a friend could keep for a revoked party what nobody saw.
- **What a word says is narrow**: of this commit, against these revokes or changes of keys. A word against what its writer had not heard of would undo it unasked.
- **A new grant brings nothing back** of what fell, nor of what was written meanwhile, since a date says nothing. What is wanted is written again.
- **Each part is judged on its own thing**, not the commit as a whole: a node that holds one of two things written cannot judge the other.
- **Changing an actor's keys** asks the same question of all that its old keys signed, on every thing. Behind the actor each commit also says, sealed, who wrote it one step in, so those there know a commit of somebody still in from one made up with old keys. Outsiders have only the word.
- **Who revokes replaces the keys at once**, as far as they may; what lies further waits for somebody who may. That is best effort, and no promise (vision/permissions.md, Indirect revocation).
- **A snapshot is trusted for values, and for nothing else**: not for who wrote what it carries, nor when.

**A revoked reader's copy.** The write that ends a role says whether the copy stays (spec/keys.md §13). Its writer fills that in from the thing's setting. Were the setting read later, by each node, then a later change of it would change endings of the past, and nodes would differ.

**The last admin.** A thing goes without an admin only by a call that says so (`leave_adminless`): a question asked at the node, and nothing on the wire. Two admins who leave at once, unaware, still leave none. Its actors go on reading and writing as granted, nobody grants but by may-grant, and nothing mends it. What ends with the thing behind an actor goes past the question: issues/close-leaves-adminless.md.

**Admin-only aspects** have `^` in their key, so that any node tells from the key alone, with no schema, that one needs admin.

## Sharing
- **One thing**: a grant on it. That costs a seal of over 1 KB for each actor, and a new key after each revoke.
- **Many things that are shared as a unit**: mint them with one actor, or grant that actor a role on each, and let people in on the thing behind it. A reference shares nothing, so neither does a list of things.
- **Writing in a shared space needs write** on its thing, as a blind store takes content by a writer's stamp alone.
- **Handing a thing over**: grant the new party admin, then revoke the old one. The tid stays. Many things go over at once by handing over the thing behind the actor that administers them. Or mint a new thing and write the current values there, which loses authors, history and what others may purge. A copy that takes the history along was turned down: it meets purge, retention, validity and arrival order everywhere.
- **Writing unnamed** needs no machinery: a fresh actor let in by a link, or several people who act as one.
- Turned down: a separate thing to hold the roles of each thing (twice as many things), and a thing that lists the tids it shares (nobody can judge a write before syncing the whole list).
- Not promised: hiding from who watches the network, times or style; that a revoke reaches anybody before a node of the revoker's next syncs.
