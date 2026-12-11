# Links
> Summary: Links and locators: what a link is (K, the link key L, the seed thing, the link text), redeeming it, a joiner's leave, ending and finalizing a link, and locators, links holding no secret.

**Principle:** a link is an actor K granted on the target and a link key L holding a role on K; redeeming is a may-grant grant by L.

## Properties
- **Ordinary parts**: a link adds no rule to judging: K and L are things, a join a may-grant grant, an end a removal.
- **Bounded**: whoever holds a link's text reads what K reads and may add holders to K up to the link's role; it lowers and removes no one but L.
- **Ends**: once a sharer node has removed L by an explicit write, no join stands that this node had not received. Removing K's grant on the target takes the target from every joiner.
- **A locator gives nothing**: it finds a thing for a node that already holds a role on it, or for anyone where the public does.

## 1. Link
A link is two things, K and L, and a text naming them.
- **K**, the link's thing: an actor minted with admin S, a thing the sharing node is an admin of, of its choosing (such as an account, notes/accounts.md), its creation record's `link` field naming the target (spec/wire.md §3). K holds a grant at the link's role r, read or above, on the target, and holds the target by a strong in its `holds.0`. S is K's only admin.
  - The `link` field is its creator's word: no node checks it and no authority depends on it; only a joiner's leave reads it (§3).
- **L**, the **link key**: a thing minted with the key the link's seed derives, its creation record naming K (spec/wire.md §3), its secrets derived from the seed (spec/crypto.md §3), holding a grant at r with the may-grant flag on K.
  - L is K's holder like any: every commit boxing it carries its claim (spec/sync-store.md §3), sealed to the KEM key its seed's read secret derives. The sharer writes L's `keys.0`.
- **The seed thing**: the sharer keeps the seed on a thing minted with admin S, in aspect `link:seed.0`, a map {0: K's tid, 1: the seed, 2: the target's tid, 3: single use}, held with K by strongs from S's `holds.0`.
- The sharer mints K, L and the seed thing in the transaction making the link, and holds L as K's holder, by no strong (spec/sync-set.md §2 Minting a thing).
- A client making the link writes K's `retention^.0` setting (spec/history.md §3) with `retain` true where the target's default (spec/permissions.md §2.2) then says retain.
- **Link text** (spec/wire.md §10) encodes L's seed, the target's tid, K's tid, K's unit, and **the link's peers**: the sharer node's dialable key and relays, and the addresses the sharer node is configured to dial.
- `until` on L's grant expires the link. **Single use** (the link's `flags` bit 0, spec/wire.md §10): the join also removes L's own grant, in the same commit (a self-removal, spec/permissions.md §2.3).
- **Bearer use**: acting as L without writing anything. Read only.

## 2. Redeem
A redeemer opens K's unit by L's claim and, once K's grant on the target is held, grants its joiner on K as L.
- **First contact**: the redeemer dials each of the link's peers, its first URL first, each with an ephemeral transport key. Each serves K's unit as at any peer when it holds it: the sharer's node as a peer that reads it, a configured node as one that keeps it in a blind store. The redeemer finds K through its shared set (L's claim key at the head, spec/sync-opens.md §4) and opens K's unit there as at any peer.
  - The peers are the sharer's explicit choice; a link without them reaches the redeemer only through peers it already shares K with. The sharer's node serves K's unit and the target's from its own store (spec/sync-store.md §5).
- **Redeem**:
  1. Derive L's keys from the seed.
  2. Ask Head of K's unit, open it by L's claim key at the head (spec/sync-opens.md §4), take K's secrets by L's claim (spec/sync-store.md §3), and pull K's unit and L's boxes.
  3. Wait until the held role history shows K's grant on the target (a client making a link delivers that grant under K's unit); grant nothing without it.
  4. Signing as L, grant the **joiner** (the thing the redeemer joins for: an own thing, or a thing its own things administer, such as its account) role r on K by may-grant, and seal K's secrets to it. L writes in commit form and deposits the commit under K's unit (spec/sync-deposits.md §1) unless r is write or above.
- **Redeeming** writes, in the join's transaction, strongs to K and to the target in the joiner's `holds.0`, each unless a strong in the node closure reaches it already (the link alone holding it is not enough, spec/sync-set.md §4).
- A thing holding K by a grant (joined by any node acting as it) writes no other join: a redeem of the link for it is done at once, and one under way stops.
- A redeemer keeps the seed until its grant is at a source of K's unit (a peer holds it, or the sharer's node applied it), proving L on every connection to the sharer's node until then, and SHOULD discard it then.
- **Kept peers**: once its join is held, the redeemer keeps the link's peers, not the seed, as addresses to dial (spec/sync-opens.md §1 Where to dial) while it follows the thing they serve: an own thing holds a role on K by a grant, that join may still stand (it grants an own thing, and L's grant is lowered with no explicit write since: an unfinalized single-use race, §4), or a strong in the node closure names K or the target. However the role ended, a node that heard its removal but not a grant again behind it still finds the sharer.
- **The link has ended**, and the redeemer stops, when either holds:
  - every route of K's unit (the link's node and the peers it shares K with, as known) has failed to open it, at least one by refusing L's claim key;
  - a held role history shows L's grant, or K's on the target, removed or past `until`.
- A link's end is read only from its sharer's filter; a sharer node not syncing K reads as refused while the link may stand (L's finalize, §4, is the end that holds), and a node holding it opens nothing by L.
- **A redeemer not joined** within a time of its node's choosing (local policy) stops; redeeming the link again starts afresh. A redeemer that stops, for any reason, forgets the seed and so loses read access to K and what K holds (spec/keys.md §15 Lost access).
- A rotation of K by a holder's departure (a joiner's leave, a removal) changes nothing for the link: L stays a holder and the rotation carries its claim.

## 3. A joiner's leave
A joiner leaves K once K no longer holds the target.
- **Joiner's leave**: a holder of K by a grant, other than L and K's mint admin, leaves K (a self-removal, spec/permissions.md §2.3) once a held role history shows K's grant on the target the `link` field names removed or past `until`; K's grant on any other thing ends nothing. A node acting as it MUST write it once it holds that history.
- A grant of K on the target again brings back no joiner.

## 4. Ending a link
A link ends when L leaves K; a sharer node's explicit removal of L decides which joins stand.
- **Finalized**: like any ended grant, L's grant past `until` is finalized by any writer of K (spec/permissions.md §2.3 Finalize). That finalize rotates K and puts nothing in question.
- **Sharer's removal**: a sharer node is one that holds the link's seed thing and admin on K. It also finalizes L, by an explicit removal of L (spec/validity.md §1).
- A sharer node MUST write that removal once L's grant has expired, been self-removed or been finalized, with no explicit write on it since.
- It writes the removal only after a complete pass of K's units (spec/sync-status.md §1), however long the pass takes. For an expiry, the pass ends after `until`.
- The explicit removal puts L's may-grant grants in question: one its frontier names stands, and one it does not name is dropped (spec/validity.md §1.4).
- An explicit removal of L from K, finalizing or not, removes S's strong to the seed thing in the same transaction, so the seed thing goes (spec/sync-set.md §3).
- A joiner that may still hold the seed is removed only together with L, both removals in one commit with one rotation of K; a new link is a new L.
- A removal from S does not end a link: the removed party reads through L until L is removed from K. An implementation MUST tell whoever removes a holder of S which of S's links still work, and let any node acting as S remove their L.

## 5. Locators
A **locator** (spec/wire.md §10) names a thing and where to find it; it holds no secret.
- **Redeeming a locator** opens the sharing point it names as covering the target (the target where it names none) by the claim keys of the public and of its own things at the head a Head answer names (spec/sync-opens.md §4), and wants the target (spec/sync-opens.md §4 Wanted).
- It **reaches** the target once the node holds a role on it, the public's counting, by the role parts it holds of the target and of the holders on the way (read by the public's claim or its own things' claims). Once it reaches the target, the node writes a strong to it in the joiner's `holds.0` unless the node closure holds it, and nothing else.
- Once the node closure holds the target, the node keeps the locator's peers as a link's (§2 Kept peers), the target in K's place.
- A locator is followed as a redeemer not joined is (§2), except one to the thing its node thing's `settings^.0` names (spec/sync-set.md §1 Settings): that one is followed until the node closure holds it.
