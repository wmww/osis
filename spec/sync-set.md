# Sync: what a node holds
> Summary: The node root, the dial list, the node closure (what a node holds and how: read, kept in a blind store or wanted), its units and sync set, what it may write, how a thing is released, who is waited for, what a redeeming link holds.

**Principle:** a node holds exactly its node closure: what its node root reaches by strongs, each thing as the node's role there gives. Strongs decide what a node holds, roles only how. There is no other list, and nothing waits for a peer that is not connected.

## 1. Node root
- **The node's actor**: a freestanding actor (spec/actors.md §1), whose key never leaves the node.
- **Node root** N: a thing as any, minted with the node's actor, from which the node closure starts (§2). The node makes both at its first start. On N stand:
  - `holds.0`: the node's strongs;
  - `clients^.0`: whom the node acts for;
  - `settings^.0`: the thing that holds the node's settings.
- **Settings**: a node's settings (`caps^.0`) are the entries keyed by the node's actor on the thing N's `settings^.0` names, while that actor has write or admin there. With no such thing or entry, the defaults hold.
- **Dial list** `dial.0`, on any thing: entries of nodes, each keyed by its node name for the actor it writes that thing as (spec/sync-opens.md §2), with its dialable key and URLs (spec/sync-transport.md §3). A node keeps its own entry, on each thing N's `dial_on^.0` names, as soon as it may write there. The thing's readers dial them (spec/sync-opens.md §1).
- **Notifications**: what a node reports to its user (data refused, faults, forks, being stranded) are fires of `notification~0` on N, by the node alone, kept as N's `retention^.0` says, which the node writes at its first start (spec/history.md §7 Signals). A notification names things, actors and commits by weaks and IDs and MUST NOT copy another thing's values. Which reports a node makes is local policy.

## 2. The node closure and units
- **Whom the node acts as**: the node's actor and the public with every role, and each actor of a thing on which one of these has read or above, with the lesser of the two roles; and, at read, the actor of each link it redeems (spec/links.md §2). The least set these rules give, by the grants alone: a node that has not got an actor's new keys yet has lost nothing by that.
- **The node's role** on a thing is the best that its grants give one of these, no more than that one's own role. The grants of a thing it holds or redeems count, those it has only inside a kept unit do not.
- **Node closure**: N, while the node has a role there, and what the walk from it by strongs reaches. Whoever takes the node's role on N leaves it empty. At a strong to X, whose grants the node holds:
  - role read or above: X is **read**, and the walk goes on from X's strongs;
  - role sync, or X pending on a fork (spec/validity.md §5.4): X is **kept in a blind store**, and the walk stops there;
  - no role: X is not held.

  It is the least set these rules give, a role counting only by grants and actors of what is already in it, and follows every change of them. A grant alone makes no node hold a thing: the grantee adds the strong.
- **Wanted**: the target of a strong in the node closure whose grants the node does not hold, or that give it no role. The node asks its peers for it (spec/sync-opens.md §4 Wanted).
- **Readable closure** of a thing T: T, and each thing T's keys open that strongs reach from T through such things only. **T's keys open** X where X's grants give read or above to the public, or to an actor that whoever reads T acts as by that alone: T's own, and on as above. All readers holding the same data compute the same one.
- **Units**, each named by its kind and the address of its thing or actor (spec/wire.md §8). A unit's **scope** is the things whose commits it holds; a commit goes under every unit whose scope holds a thing it touches (spec/sync-judgement.md §1).
  - X's **thing unit**: scope X.
  - T's **kept unit**: scope T's readable closure.
  - F's **key unit**, F an actor: no scope, only its record and successions (spec/actors.md §1), and what these tell.
- **Sync set**, the units a node syncs:
  - the thing unit of each thing it reads;
  - the kept unit of each thing it keeps in a blind store;
  - the key unit of the node's actor, and of each actor that a thing it holds or wants names (spec/sync-judgement.md §2 Names);
  - the units of a link it is redeeming (§4).
- **Kept units at readers**: a node reading T syncs T's kept unit too, exactly while some peer, connected or with a record, names that unit as a store, or wants T where T's grants give it sync and no more. It shares it with every peer that names it.
- **Not held**: a strong whose target the node does not hold is no error. The write that adds it succeeds, and the node reports it (`not_held`, §1 Notifications).
- **Writing** and **Minting a thing**: the commits of one storage transaction may mint a thing, or write one outside the node closure, only if that thing is in the node closure at the transaction's end. Else the node refuses them all (`Invalid`). A vouch the node owes (spec/validity.md §1.8) on a thing it does not hold waits until it does.
- **Cost**: a change of the node closure costs work in proportion to what it adds or removes; a record or role change, to the units it changes. A change of an actor's keys writes its key unit, whatever number of things it has roles on.

## 3. Release
- **A thing goes when its last reference goes**: every node holding it releases it, waiting for no absent peer.
- **Release**: when the walk no longer reaches R, the node drops R after one pass over its connected sources: once each source of each unit that held R, but those full or refusing, is caught up (spec/sync-status.md §1) by streams read to their end from Pulls sent after R left. With no source, at once. If R is back in the node closure by then, nothing happens.
- **Nothing of R stays**, the node's own writes on it not yet held elsewhere included, but what spec/history.md §12 (What a held thing needs) keeps of a thing outside the node closure. R is not destroyed: it may be fetched again, and what arrives of it then counts as never received.
- **Stopping**: a unit that leaves the sync set is synced until the same pass has ended. Then the node names it no more, drops it from every record (spec/sync-opens.md §5) and shreds its entries (keys and wraps erased).
- An own self-revoke not yet out keeps its thing's grants and unit until it is (spec/keys.md §12). A loss of read on R that is due (spec/keys.md §12) is carried out before R is dropped, so a **retained copy** (spec/keys.md §13 Retain) is made, and stays, read only.
- **Lowering from read to sync** is no release: the thing becomes kept in a blind store (spec/sync-judgement.md §6).
- **To be waited for** on S is a peer that shares S, whose record holds S as shared, or that is connected and did not state yet all it shares (spec/sync-opens.md §4 Settled), as long as S's grants give it a role. A peer sharing S by Answering alone is not (spec/sync-opens.md §4).

## 4. Redeeming
While a node redeems a link, the thing unit of its target and the key unit of its actor L are in the sync set: the target wanted until its grants are held, then held by the node's role, L's counting, as if in the node closure (spec/links.md §2 Redeem). A locator's target is wanted until the locator reaches it (spec/links.md §5) and the node closure holds it.
