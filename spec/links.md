# Links
> Summary: Links and locators: what a link is (K, its key actor L, the seed thing, the link text), redeeming it, a joiner's leave, ending a link, locators, and the text by which an actor's keys are shown.

**Principle:** a link is a thing actor K granted on the target and a key actor L holding a role on K; redeeming is a may-grant grant by L.

## Properties
- **Ordinary parts**: a link adds no rule to judging: K is a thing, L a key actor, a join a may-grant grant, an end a revoke.
- **Bounded**: whoever holds a link's text reads what K reads and may add actors to K up to the link's role; it lowers and revokes no one but L.
- **Ends**: once a sharer node has ended the link, no join stands that this node had not received, and nobody but an admin of K adds an actor to it. Revoking K's grant on the target takes the target from every joiner.
- **A locator gives nothing**: it finds a thing for a node that already holds a role on it, or for anyone where the public does.

## 1. Link
- **K**, the link's thing, is an actor holding a grant on the target at the link's role r, read or above, and a strong to the target in its `holds.0`. Its mint admin and only admin is S, a thing the sharing node is an admin of, of its choosing (such as an account, notes/accounts.md). Its creation record's `link` field names the target (spec/wire.md §3). That is its creator's word: no node checks it and no authority depends on it; only a joiner's leave reads it (§3).
- **L** is the key actor of the link's 32-byte seed, holding a grant at r with the may-grant flag on K, with a seal as any actor has.
- **The seed thing** keeps the seed for the sharer: a thing minted with admin S, its aspect `link:seed.0` a map {0: K's tid, 1: the seed, 2: the target's tid, 3: single use, 4: the end date, absent where it has none}. S's `holds.0` holds it and K by strongs.
- The sharer makes these in one storage transaction. A role commit on K makes it an actor and grants L, and one on the target grants K; a redeemer that meets only some of them waits for the rest (§2). It writes K's `retention^.0` setting (spec/history.md §3) with `retain` true where the target's default (spec/permissions.md §2.2) then says retain.
- **Link text** (spec/wire.md §10) encodes the seed, the target's tid, K's tid, the end date, single use, and **the link's peers**: the sharer node's dialable key and relays, and the addresses the sharer node is configured to dial.
- **End date**: from then on no redeemer joins by the link (§2), and a sharer node ends it (§4). It is the sharer's word, no part of any grant, and never changes: a link to last longer is a new one.
- **Single use**: the join is followed by L's leave of its own grant, a second role commit in the same transaction (spec/permissions.md §2.3).
- **Bearer use** is acting as L without joining: for reading only.

## 2. Redeem
- **First contact**: the redeemer dials each of the link's peers, its first URL first, each with an ephemeral transport key. It proves L there (spec/sync-opens.md §2), asks for K and the target, and is served as any actor with a role on K is, by a node that reads K or keeps it in a blind store. A link without peers works only through peers the redeemer already connects to.
- **Redeem**:
  1. Derive L from the seed, and as L take K's grants, keys and content.
  2. Wait until the held role commits show K's grant on the target; grant nothing without it.
  3. As L, on K, grant the **joiner** role r by a may-grant grant, with its seals. The joiner is the thing the redeemer joins for: an own thing, or a thing its own things administer, such as its account. Every node holding K takes the grant on its own signature (spec/sync-store.md §3).
  4. In the same transaction write strongs to K and to the target in the joiner's `holds.0`, each unless a strong in the node closure reaches it already (being followed as the link's, spec/sync-set.md §4, is not enough).
- **Joined once**: for a joiner that holds K by a grant already, whichever node made it, a redeem is done at once, and one under way stops. A client SHOULD also start none for a joiner whose role on the target, the public's aside, is at least what the link gives.
- **The seed** is kept until another node holding K holds the grant, the redeemer proving L on every connection to the link's peers until then, and SHOULD be discarded then.
- **Kept peers**: once its join is held, the redeemer keeps the link's peers as addresses to dial (spec/sync-opens.md §1 Where to dial) while a strong in the node closure names K or the target, an own thing holds a role on K by a grant, or the join of an own thing may still stand: L's grant is lowered with no explicit write since (a single-use race, §4).
- **The link has ended**, and the redeemer MUST NOT join, when its end date has come by the redeemer's clock, or when held role commits, or what a peer answers of an ended role (spec/sync-opens.md §6), show L's grant, or K's on the target, revoked.
- **A redeemer not joined** within a time of its node's choosing (local policy), or by a link that has ended, stops; redeeming the link again starts afresh. One that stops forgets the seed and so loses K and what K reads (spec/keys.md §12).

## 3. A joiner's leave
- **Joiner's leave**: an actor on K by a grant, other than L and K's mint admin, leaves K (a self-revoke, spec/permissions.md §2.3) once the held role commits show K's grant on the target the `link` field names revoked. A node acting as it MUST write it once it holds them. K's grant on any other thing ends nothing.
- A grant of K on the target again brings back no joiner.

## 4. Ending a link
A link ends when nobody but K's admins may add actors to it; a sharer node's explicit revoke decides which joins stand.
- **K's adders**: L, and every actor but S whose grant on K carried the may-grant flag and has had no explicit revoke since: whoever holds the link may hand L's flag on (spec/permissions.md §2.3 May-grant grant).
- **Sharer's revoke**: one explicit revoke (spec/permissions.md §2.3) of L and all of K's adders, in one commit. Of the grants the adders made, those its list names stand, and the others fall (spec/validity.md §1.4). It removes S's strong to the seed thing in the same transaction, so that goes too (spec/sync-set.md §3).
- **Who and when**: an admin of K may write it at any time. A **sharer node**, one that holds the seed thing and admin on K, MUST write it unasked once the link's end date has come by its clock, or L has revoked itself, while any of K's adders has had no explicit revoke since; but only after a complete pass of K's units (spec/sync-status.md §1) begun once it was due, however long that takes.
- **Revoking a joiner** that may still hold the seed takes K's adders with it, in one commit with one rotation of K; a new link is a new L.
- A revoke from S ends no link: the revoked party reads through L until the link ends. An implementation MUST tell whoever revokes an actor of S which of S's links still work, and let any node acting as S end them.

## 5. Locators and shown keys
- A **locator** (spec/wire.md §10) names a thing and where to find it; it holds no secret. **Redeeming** it dials its peers and, unless the node closure holds the target already, wants it (spec/sync-opens.md §4 Wanted).
- It **reaches** the target once the node holds a role on it, the public's counting. The node then writes a strong to it in the joiner's `holds.0`, unless the node closure holds it, and nothing else.
- Once the node closure holds the target, the node keeps the locator's peers as a link's (§2 Kept peers), the target in K's place.
- A locator that does not reach its target stops as a redeemer does (§2 A redeemer not joined), except one to the thing its node root's `settings^.0` names (spec/sync-set.md §1 Settings): that one is followed until the node closure holds it.
- **Shown keys**: a user hands a key actor to be granted as text, its public keys (spec/wire.md §3).
