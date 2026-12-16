# A roster that decides who is served it
> Summary: A candidate design for storing and syncing a thing's roster: a node looks the asker up in its own copy of the roster instead of asking for a secret the roster controls. What each party gets, what goes, the weak points, and what is not yet known. Modelled small, not built.
> Priority: normal
> Tags: tess-call, keys, perm, sync, security, keys-rethink

Detail, the other designs and the model results: notes/studies/served-roster.md. What any design must face: issues/keys-permissions-rethink.md. Below, **modelled** means checked in a small model; the rest is reasoning.

## The problem
A roster is encrypted under a secret that changes at every removal, and only holders get the new one. So a node that was away may need a secret to read that it lost the right to that secret. Claims, opens by old credentials, certificate epochs and stubs kept for good all exist to hand such a node enough of the past.

## The design
Everyone with a role on a thing may read its whole roster, blind stores included. That is so today. So the roster itself can say who may have it:

1. **Asking.** A node asks a peer for thing T and proves which holder of T it acts for, with a key only that holder's members have.
2. **Answering.** The peer looks the holder up in its own copy of T's roster:
   - it has a role: the peer serves the whole roster, and the content that role allows;
   - its role ended, and the asker still holds something of T: the peer serves the write that ended it, with what is needed to judge it;
   - otherwise: refused, as for a thing the peer does not have.
3. **Reading.** A node acts on what it holds. It reads at once, offline too, and stops once it holds a removal.
4. **Content keys** work as today: sealed to each holder, changed after a removal.

**Alice grants Bob a note.** His laptop gets in through any node that has the grant, a blind store included.
**Alice removes Bob while his laptop is off.** It reads what it has. The first node it meets that knows tells it, however many key changes it missed.
**Bob buys a phone after the removal.** A node that knows refuses it.

### Holders that are things
Bob's laptop is a holder of Bob's account, and the account is a holder of the note. The same rule applies at each level, starting from the thing the node holds a role on directly:
- The laptop first asks for the account. If it was removed there, it learns that from the account's roster and stops acting for the account.
- If it is still a member, it gets the account's current key and proves with it at the note.
- A peer shown an out-of-date key of the account answers only that the key is out of date.

No node then has to explain a removal that happened inside a holder. This part is not modelled, and it is the normal case in osis, so it is the first thing to check.

## Does the roster need its own key?
Nodes that may have the roster may read it, and connections are encrypted, so between them a key adds nothing. It matters only where a node carries roster entries it may not read: a blind store of a thing D that also carries, unread, the things D's readers reach.

- **A key that never changes** is simplest, and is what was modelled. A removed party keeps it, so later roster entries are kept from it only by honest nodes refusing it.
- **A key that changes at each removal**, handed over with the roster, protects little more than that: whoever could pass on the entries could pass on the key. It helps only against someone who gets entries from a node that cannot read them.

So a permanent key looks acceptable unless the carried case shows otherwise. How readers behind such a blind store get the key, and whether someone who left D can still use it, is open.

## Forgetting after a removal
Which promise holds here is open (issues/keys-permissions-rethink.md). With this design a node that forgot everything is simply refused, so the loop of forgetting and being served again mostly goes. Three cases are left:
- **A peer that has not heard of the removal** would serve it again. Telling connected peers before forgetting fixes the modelled cases.
- **The other side of a fork** still offers it the thing. It has to remember its side (modelled), which is something a node that never had a role would not hold.
- **A hostile peer** can offer it again and again. This needs a rule such as: ask a peer again only once its answer changed. Not modelled.

## Weak points
- **Two holders who cannot meet.** Bob and Carol were each removed, then granted again by different admins. Each knows only of the other's removal, so each refuses the other until a third node helps (modelled). Likely fix: the asker shows its newer grant. The cost is that a truly removed party can be shown one grant that is not its own.
- **Half-heard news.** An admin who heard of Bob's removal but lacks the grant before it cannot pass the removal on. A grant it makes next can reach Bob through a node that has not heard (modelled).
- **Blind stores** see which holder each visitor acts for. The spec allows this already (spec/sync-store.md §2, What a sync holder learns).
- **Hiding readers from each other** (issues/readers-see-readers.md) gets harder: the roster has to name whoever is let in.
- **Large rosters.** Everyone with a role holds all of it, as today.

## What it removes and leaves
- **Goes**: claims and step keys, proofs per epoch, opens by old credentials, certificate epochs, stubs served to everyone who ever had a role.
- **Comes**: a proving key per holder, telling peers before forgetting, role writes that name the role writes they build on, perhaps a roster key.
- **Not touched**: forks and rings, things that read each other, which of a removed writer's writes count, snapshots, and other things' rosters shown in the evidence that a write was allowed.

## To find out, in order
1. Does it hold with things holding things, two levels deep and in a loop?
2. How does it work for things carried unread inside a blind store?
3. The two weak points above that the model found, with their fixes.
4. Joining by a link, and things the public reads.
