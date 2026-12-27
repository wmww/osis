# Links
> Summary: Links and locators: what a link is (K, its key actor L, the seed thing, the link text), redeeming it, a joiner's leave, ending a link, locators, and the text by which an actor's keys are shown.

**Principle:** a link is a thing actor K granted on the target and a key actor L holding a role on K; redeeming is a may-grant grant by L.

## Properties
- **Ordinary parts**: a link adds no rule to judging: K is a thing, L a key actor, a join a may-grant grant, an end a removal.
- **Bounded**: whoever holds a link's text reads what K reads and may add actors to K up to the link's role; it lowers and removes no one but L.
- **Ends**: once a sharer node has ended the link, no join stands that this node had not received, and nobody but an admin of K adds an actor to it. Removing K's grant on the target takes the target from every joiner.
- **A locator gives nothing**: it finds a thing for a node that already holds a role on it, or for anyone where the public does.

## 1. Link
- **K**, the link's thing: an actor minted with admin S, a thing the sharing node is an admin of, of its choosing (such as an account, notes/accounts.md), its creation record's `link` field naming the target (spec/wire.md §3). K holds a grant at the link's role r, read or above, on the target, and holds the target by a strong in its `holds.0`. S is K's only admin.
  - The `link` field is its creator's word: no node checks it and no authority depends on it; only a joiner's leave reads it (§3).
- **L**: the key actor of the link's 32-byte seed, holding a grant at r with the may-grant flag on K, boxed as any actor is.
- **The seed thing**: the sharer keeps the seed on a thing minted with admin S, in aspect `link:seed.0`, a map {0: K's tid, 1: the seed, 2: the target's tid, 3: single use, 4: the end date, absent where it has none}, held with K by strongs from S's `holds.0`.
- The sharer writes these in one storage transaction: a role commit on K making it an actor and granting L, one on the target granting K, and the content. A redeemer that meets only some of them waits for the rest (§2).
- A client making the link writes K's `retention^.0` setting (spec/history.md §3) with `retain` true where the target's default (spec/permissions.md §2.2) then says retain.
- **Link text** (spec/wire.md §10) encodes the seed, the target's tid, K's tid, the end date, single use, and **the link's peers**: the sharer node's dialable key and relays, and the addresses the sharer node is configured to dial.
- **End date**: from then on no redeemer joins by the link (§2), and a sharer node ends it (§4). It is the sharer's word, no part of any grant, and is not changed: a link to last longer is a new one.
- **Single use**: the join is followed by L's leave of its own grant, a second role commit in the same transaction (spec/permissions.md §2.3).
- **Bearer use**: acting as L without writing anything. Read only.

## 2. Redeem
- **First contact**: the redeemer dials each of the link's peers, its first URL first, each with an ephemeral transport key. It proves L there (spec/sync-opens.md §2), asks for K and the target, and is served as any actor on K's roster is: by a node that reads K, or one that keeps it in a blind store.
  - The peers are the sharer's explicit choice; a link without them reaches the redeemer only through peers it already connects to.
- **Redeem**:
  1. Derive L from the seed, open a connection as L, and take K's roster, keys and content.
  2. Wait until the held role commits show K's grant on the target; grant nothing without it.
  3. As L, on K, grant the **joiner** (the thing the redeemer joins for: an own thing, or a thing its own things administer, such as its account) role r by a may-grant grant, with its boxes. Every node holding K takes it on its own signature (spec/sync-store.md §3).
- **Redeeming** writes, in the join's transaction, strongs to K and to the target in the joiner's `holds.0`, each unless a strong in the node closure reaches it already (the link alone holding it is not enough, spec/sync-set.md §4).
- A thing holding K by a grant (joined by any node acting as it) writes no other join: a redeem of the link for it is done at once, and one under way stops. A client SHOULD also start none for a joiner whose role on the target, the public's aside, is by the grants held at least what the link gives, or that has one where the link has ended.
- A redeemer keeps the seed until its grant is held by another node holding K, proving L on every connection to the link's peers until then, and SHOULD discard it then.
- **Kept peers**: once its join is held, the redeemer keeps the link's peers, not the seed, as addresses to dial (spec/sync-opens.md §1 Where to dial) while it follows the thing they serve: an own thing holds a role on K by a grant, that join may still stand (it grants an own thing, and L's grant is lowered with no explicit write since: a single-use race, §4), or a strong in the node closure names K or the target.
- **The link has ended**, and the redeemer stops, when its end date has come by the redeemer's clock, or held role commits, or what a peer answers of an ended role (spec/sync-opens.md §6), show L's grant, or K's on the target, removed. A redeemer MUST NOT join by a link that has ended.
- **A redeemer not joined** within a time of its node's choosing (local policy) stops; redeeming the link again starts afresh. A redeemer that stops, for any reason, forgets the seed and so loses K and what K reads (spec/keys.md §12).

## 3. A joiner's leave
A joiner leaves K once K no longer holds the target.
- **Joiner's leave**: an actor on K by a grant, other than L and K's mint admin, leaves K (a self-removal, spec/permissions.md §2.3) once the held role commits show K's grant on the target the `link` field names removed; K's grant on any other thing ends nothing. A node acting as it MUST write it once it holds them.
- A grant of K on the target again brings back no joiner.

## 4. Ending a link
A link ends when nobody but K's admins may add actors to it; a sharer node's explicit removal decides which joins stand.
- **K's adders**: L, and every actor but S whose grant on K carried the may-grant flag and has had no explicit removal since: whoever holds the link may hand L's flag on (spec/permissions.md §2.3 May-grant grant).
- **Sharer's removal**: one explicit removal (spec/permissions.md §2.3) of L and all of K's adders, in one commit. An admin of K may write it at any time, with the link's seed thing or without; a **sharer node**, one that holds the seed thing and admin on K, writes it unasked.
- A sharer node MUST write that removal once the link's end date has come by its clock, or L has removed itself, while any of K's adders has had no explicit removal since.
- It writes the removal only after a complete pass of K's units (spec/sync-status.md §1) begun once it was due, however long the pass takes.
- Of the grants the adders made, those its list names stand, and those it does not name fall (spec/validity.md §1.4).
- A sharer's removal removes S's strong to the seed thing in the same transaction, so the seed thing goes (spec/sync-set.md §3).
- A joiner that may still hold the seed is removed only together with K's adders, in one commit with one rotation of K; a new link is a new L.
- A removal from S does not end a link: the removed party reads through L until the link ends. An implementation MUST tell whoever removes an actor of S which of S's links still work, and let any node acting as S end them.

## 5. Locators and shown keys
- A **locator** (spec/wire.md §10) names a thing and where to find it; it holds no secret. **Redeeming** it dials its peers and wants the target (spec/sync-opens.md §4 Wanted). One of a target the node closure holds already is dialed alike and wants nothing more.
- It **reaches** the target once the node holds a role on it, the public's counting. The node then writes a strong to it in the joiner's `holds.0` unless the node closure holds it, and nothing else.
- Once the node closure holds the target, the node keeps the locator's peers as a link's (§2 Kept peers), the target in K's place.
- A locator is followed as a redeemer not joined is (§2), except one to the thing its node thing's `settings^.0` names (spec/sync-set.md §1 Settings): that one is followed until the node closure holds it.
- **Shown keys**: a user hands a key actor to be granted as text, its public keys (spec/wire.md §3).
