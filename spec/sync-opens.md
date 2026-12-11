# Sync: connections and opens
> Summary: Whom a node dials, connection proofs and policy, the pair's record and statements, opens per sharing point (the one open rule), the shared set (listing, the held-set log, wanted things), filters and Offer, outdated opens, positions.

**Principle:** each side opens a sharing point toward a peer only on its own proof, judged on what it holds now, that the peer holds its secrets, and shares a unit only where an open covers its thing; who dialed proves nothing. Connecting never depends on what the other side holds: first a connection, then opens, then the shared set.

## Properties
- **What a peer learns** of a unit S from a node holding it, with no open covering S's thing between them: only what a unit the node does not hold would tell it (§4 What a request is answered), but, where the peer has a proven role on S's thing or the public holds one, S's head (public values alone), each move of its head or head claim keys, and at a record's take each change of the node's credentials of S since the record's `acked_pos` (§5 HeadMoved). Besides: the filter's entry count and random bits; beacons are unlinkable across peers. Only Units, Wants, Found, Head, HeadMoved and Deposit items name a unit or a thing (§4 Finding units, Wanted; spec/sync-deposits.md §1 Sending).
- **Public values open nothing**: holding only S's public values (a Head answer, its public keys) opens nothing; a claim key's open signature reflected through a second dial, or an older sync epoch's sync proof, opens nothing beyond the superseding entries of that epoch (§6).
- **A removed holder** gets nothing after its removal's rotation from a node holding that rotation, whatever order that node logged entries in: its older sync proof is served only the superseding entries of that epoch (§6), so a removed reader or ended link learns at most one rotation past what it read. A node not holding the rotation yet serves it as before its removal. A node removed from an account still proves its node thing and claims its path through the account, and a verifier not yet holding the removal counts the claim (§2).
- **Records**: a peer proving fresh things makes a record at each connection, holding its filter (up to 2^22 entries and as many additions, about 10 MB coded): a few dozen such connections pass `RECORD_BUDGET`, the least recently used records go, and their peers are read from the start at their next connection (§3).
- **Filter work**: a peer can force work linear in its filter per small message (each additions page re-sorts and tests); there is no rate limit.

## 1. Connections
- A node connects to peers below this layer (spec/sync-transport.md); this section says only whom it dials and when.
- **Where to dial** (addresses are priorities, never a filter on what opens): the `dial.0` entries of the things it reads (its accounts' other nodes, contacts' nodes on their profiles, spec/sync-set.md §1), a link's or locator's peers (spec/links.md §2 First contact, spec/links.md §5 Redeeming a locator), configured addresses, and every node the transport discovers (spec/sync-transport.md §4). Nothing else is learned from others' data: a reader dials a node keeping S in a blind store only at an address it knows so.
- **Whom to dial**: the nodes listed in `dial.0` of the things it reads, the nodes of things that hold sync or above on a unit it reads (a role on its thing, directly or through other holders, by the rosters it holds) where it knows an address of them, for what it keeps in a blind store, its granter's nodes (by its granter's profile, where it holds it), and discovered nodes; within `max_peers` (local policy), which counts connected nodes that share something, never candidates.
- **Keep or close**: a connection a node dialed stays while its shared set has a member, an Offer or a statement of its is unanswered, a deposit to it may land (one out, ready or refused for now), or the peer may still answer what this side sent; else the dialer closes it. The peer may still answer until a Ping the dialer sent with all of this already so comes back with no other frame before it. A listener closes none for sharing nothing (spec/sync-transport.md §5).
- **Redial**: a node not connected to a peer it would dial dials it again `REDIAL_MS` (local policy) after its last dial of that peer; one whose connection it closed sharing nothing (Keep or close) only after a change this node knows of that could make the peer share something (a new unit, credential, role or address, or a link or locator it starts redeeming), and no sooner than `REDIAL_MS` after its last dial. A peer known at several addresses is dialed at the one learned at the best priority, and after a failed dial at once at the next of its others, in turn; once each has failed in a turn the rule above applies. A new address of the peer, or acting for a thing its connection did not prove (below), dials it at once. Due dials go by the priority of where the peer was learned, then the longest undialed first. At 0 a failing peer is dialed at every event and a quiet one at every change; at infinity a peer is dialed again only at a new address. Opens are never retried: they are judged again at each change (§6).
- **Dial timeout**: a dial not up `DIAL_TIMEOUT_MS` (local policy) after it started, whatever steps the transport takes, closes as failed; the redial rule then applies. At 0 no dial comes up; at infinity one silent route or peer stalls that peer for good.
- **One connection per pair**: two connections of one pair, whoever dialed each: of one record, or on both of which the peer proved the same node thing (§2). When one side dialed both, the one it dialed later stays. Otherwise the one of better route rank (spec/sync-transport.md §1, both ends see the same) stays; among two of one rank the one with the smaller `BLAKE3(key = r, dialer challenge || listener challenge)` stays, `r` each connection's own pair key. The other closes, at both ends, whatever order they arrived in, and its record, unless the one that stays holds it, goes (§3 One record per pair). A node whose dialed connection closed so does not dial that peer while the other lasts. Two connections on which either side proved nothing to the other keep no record and are not told apart: both stay. A node dials each key at most once at a time.
- A node never dials its own key. A connection proves once, at its start: a node that comes to act for a thing it did not prove on a connection (its proofs there, even none, are no exception) closes it, and a dialer dials again.
- **Policy**: which nodes a node dials, proves to and syncs with is its user's choice, overridable per node (local policy). A node may skip a dial candidate; prove nothing on a connection (its Prove or Proved then carries none, as dialer before anything is proven, as listener once the dialer's proofs are judged); or close a connection once the peer's proofs are judged. By default it dials every candidate above, proves to every peer and syncs with every peer.
- Proofs and shared sets are run only after the peer's Hello; a connection up but without the peer's Hello is no peer yet.

## 2. Connection proofs
- Each side proves the things it acts for over the connection's challenges (bytes: spec/wire.md §11.2 Prove, Proved), as its policy allows (§1): each by a signature of a signing key holding a grant on it (the record's key, or a key whose grant the proof's copies carry), with the path it claims through other things (spec/permissions.md §1 Path: its node thing and [A] for its account A). It proves its node thing first, then its other own things by ascending tid, as many as fit; a node serving no identity proves none.
- A verifier judges each proof on what it holds now with the proof's copies and records taken as received evidence, judged with the sides taking them in would record (spec/validity.md §5.2 Held first), for that judgement alone, all of one message judged together and kept with the connection alone, in order, stopping at the first proof that does not verify (it and those after it prove nothing, those before it stand): the signed thing is proven while the key hop gives a role, each claimed thing while the path to it gives a role, at its own clock (spec/validity.md §1). What a proof claims is re-judged as the verifier comes to hold more (a removal on the path ends it).
- A proof proves nothing where the reading it is judged on undoes a lowering the verifier's reading of what it holds applies: that lowering no longer applies there and its grant gives more than it set.
- A proven thing's **proven role** on a thing S is the least of what its proof's path gives (the key hop included) and the claimed thing's role on S, the public's grant aside (it proves nothing of the peer): the role who it may be (§3), waiting (spec/sync-set.md §3 To be waited for) and Stranded (spec/sync-status.md §4 Stranded) read it at. It opens nothing (§4).
- **Order**: the dialer proves first, after the listener's Hello, by one Prove (a second is answered Error 2); the listener answers with its own proofs (Proved). A dialer whose Prove is answered Error closes the connection. Each side proves once a connection, at its start.
- Nothing a connection proves comes from data a peer could write but signed grant writes; a dial list is for dialing only, never proof.

## 3. Records and statements
- **Pair key**: two nodes that each proved a thing to the other keep one record of each other, found by a 32-byte pair key `r` known only to the two. No node key finds a record.
  - After `Proved` a dialer the listener proved a thing to sends one `Resume` (spec/wire.md §11.2; a second, or one before a Prove, is answered Error 2): a fresh nonce and, for each of its records naming a thing proven in this session (most recent first), `BLAKE3(key = r, "resume" || listener static key || dialer challenge || listener challenge)`, challenges as sent in Hello.
  - A record is honoured only while a thing proven in this session is named by it.
  - A record names what its last session's proofs counted for: each thing proven. What the peer is trusted as (a report it makes), for a record kept or a connection up, and who it may be, for waiting on it (spec/sync-set.md §3 To be waited for, spec/sync-status.md §1), is judged on what this node holds now: each thing it names while the proof's path to it still gives a role here (a node removed from an account is that account no more).
  - The listener answers `BLAKE3(key = r, "resumed" || listener static key || dialer challenge || listener challenge)` of the first listed record it holds, else none. An absent or unexpected answer finds nothing.
  - On no match, both sides make a new record with `r = kdf("pair key", dialer nonce, listener nonce)`, written before the listener's answer goes (listener) or when the answer is read (dialer).
  - The listener sends its answer before any message of the connection's shared set.
  - A connection on which either side proved nothing to the other keeps no record; its pair key is `kdf("pair key", dialer challenge, listener challenge)`, kept nowhere. A dialer the listener proved nothing to sends NoRecord in place of Resume; a listener the dialer proved nothing to answers Resume Error 1, and the dialer then sends NoRecord. On NoRecord the listener runs the set under that pair key.
  - `r` and the nonces cross only inside the connection's own messages.
- **One record per pair**: a node keeps one record per node thing a peer proved. When a connection takes a record, every other record naming the node thing the peer proved on it goes, and each open such a record held is re-marked (§5 Testing) on that connection; the record of a connection closed by §1 that the one staying does not hold goes likewise. Crossed first dials make a record per connection, and a crash or a lost message may leave one at either end: it goes at the pair's next take there.
- A **record** keeps: the opens (each with the credential class, level and beacon it was opened by, the epoch it is outdated at and, below its level, the one its units needing that level are, §6, and this side's found position there), the credentials spent there (§6 Served out), this side's open statements the peer acknowledged, the peer's statements (§3 Statements), its record position with the kept incarnations and the latest the peer gave, `acked_pos`, the peer's wanted things (§4 Wanted), this side's last filter generation sent and acknowledged with its whole entries and additions since, the peer's latest filter, the stream's cursor and where each member stands (spec/sync-streams.md §4), and what this node read of the peer as a source (presence of entries per member, the class each member last joined with, the deletes it saw there and its logged-again-once state, spec/sync-judgement.md §4-§5, and the source's head, spec/sync-store.md §6 Walk). A connection that takes a record starts from all of these; a session proving other things than the record names starts with every credential pending, a whole filter and every open's units to find.
- What a node keeps of a peer lives in their record and nowhere else: no row is keyed by a node key, and a record dropped (evicted under `RECORD_BUDGET`, least recently used first, spec/wire.md §2) drops everything of that peer with it. A peer without a record is read from the start at each connection.
- **`changed_at`**: a per-sharing-point position of the node, advanced when it starts following the sharing point or a credential of it changes, durably: claim keys at the step keys of heads Head answers gave alone (held while a connection is up) do not advance it, and a change of those is tested again on each connection up. A node that stops following a sharing point drops its opens from every record in the step that stops it.
- **Statements** (bytes: spec/wire.md §11.2 Units): a side's **naming** on a connection is its own judgement now: its open of each sharing point P (its level, or closed), and within each open the units it names there with its class (§4 Finding units). It **states** each change of its naming to the record's peer, in the step that makes it, on the connection holding the record, and before it acts on anything more: before its next join of a unit (spec/sync-streams.md §4 Joining) and before it reads the peer's next message. A list or name page is a statement of each unit it carries; an answer page is the answerer's statement of each unit of the page answered. Each list, name or open page is answered by one answer page, in order (an open page by an empty one), whether or not the receiver holds the open. A statement counts as told once the peer acknowledged it (an open's or a name page's answer); a side acknowledges only what its record holds, written before the answer goes. On a connection taking a record each side first states, before any other message of the shared set, every change not acknowledged: its open of each P whose acknowledged statement is not its open now, and within each open the units of its held-set log past its found position there (§4 Changes). Statements are idempotent: one sent again changes nothing.
- **Record position**: each side's record has a position, (incarnation, count). The count moves at each write of the peer's statements; the first such write after a store start draws a new incarnation (16 random bytes), the one before kept with the count it ended at (`RECORD_INCARNATIONS_KEPT`, spec/wire.md §2, oldest dropped). A position is **of** the record when its incarnation is the record's and its count at most the record's, or its incarnation is a kept one and its count at most where that one ended. Each answer page carries the answerer's record position after the write it acknowledges; each side keeps the latest the peer gave it and names it at Resume (spec/wire.md §11.2 Resume): the dialer per record it lists, the listener in its answer. A position named so that is not of this side's record is judged by §6 Incarnations.
- **The peer's statements**: each side keeps in the record the peer's latest open statement per P and, per P open at both sides, its latest statement per unit there. An open stated closed drops the peer's unit statements there; a round's statements replace them (§4 Listing). Of the units this side does not sync it keeps only those naming the thing units of the peer's stubs and the kept units the peer keeps in a blind store (§4 Finding units; spec/sync-set.md §2 Kept units at readers).

## 4. Opens and the shared set
Two sides share a unit only within an open of a sharing point that covers its thing, and each side judges its opens on what it holds now.

- **Open**: an open of a sharing point P (spec/sync.md §1) on a connection is at **sync** or at **read**. An open at read is an open at sync too.
- A side keeping no shared set on a connection yet (before a record or NoRecord, §3) answers its shared-set requests Error 14 (spec/wire.md §11.2).
- **The rule**: P is open at a level on a connection exactly while each side follows P (spec/sync-set.md §2: read, kept in a blind store or as a stub) and holds a credential of P at that level that the other showed on this connection, judged by itself on what it holds now.
- A **credential** of P at sync is one of:
  - a **sync proof** (spec/sync-store.md §2) of a sync epoch of P whose secret this side holds;
  - a **claim key** among this side's head claim keys of P (spec/sync-store.md §3), proven by an **open signature** by it.
- An open signature is bound to the signing side and this connection: under `"osis v1 sync open"`, digest per spec/wire.md §11.2 over the author's side, P, the other side's Hello challenge and the listener's static key.
- A credential of P at read is a **read proof** (spec/wire.md §8) of a read epoch of P whose secret this side holds.
- **One open rule**: a credential of a current epoch of P at this side opens P **whole**, and the proof of a superseded epoch opens P **outdated** (§6). A current credential is of this side's head (spec/sync-store.md §3): a sync or read proof of a current epoch, or a head claim key.
- An open by a claim key stays whole while the head sync key its claim was bound to is this side's head, whatever this side tests since. A side holding no head sync key takes a claim bound to any.
- Nothing else opens P: not what a peer proved (§2), not which side dialed, not a tag on a public value, and not a claim key bound to a superseded epoch.
- **Covers**: an open of P at a level covers P and each thing on which P's effective role is that level or above (spec/permissions.md §1: through holders and record grants, by the role parts the judging side holds).
- An open does not cover P where the judging side holds P as a stub reached by a strong and holds no secret of it (spec/sync.md §1).
- For a thing unit in the stub class, an open also covers:
  - each thing whose effective role, judged so, is sync or above on a thing the open covers at sync: the holders whose role parts decide roles there;
  - each thing on which a grant write valid by the role parts the judging side holds, or the thing's record grant, ever gave sync or above to a thing the open covers at sync, whatever followed.
- **The shared set**: unit S is shared on a connection at a side exactly while, for some sharing point P, all hold:
  - the side holds P open and names S there (Finding units);
  - its record holds the peer's open of P and the peer's statement naming S there;
  - the two classes fit S's kind: of a kept unit, store or reader; of a thing unit, reader or stub.
- Each side computes the shared set from those inputs alone, at each change of one (§6); it is never negotiated.
- A unit shared within several opens is one member.
- **Finding units**: within its open of P a side **names** each unit it syncs that it judges the open covers and that the other may share:
  - a thing unit it holds read, where the open is at read and P covers its thing at read;
  - a kept unit, or a thing unit it keeps in a blind store, where P covers its thing at sync or above;
  - in the stub class, any other thing unit it syncs where P covers its thing in the stub class by its judgement.
- A found wanted thing whose record is not held is covered in the stub class by the sharing point it was found within (Wanted).
- A side names a stub-class unit unasked where it holds the thing as a stub, or where P's effective role on the thing is below read or none.
- A side reading the thing, P covering it at read and the open at sync, names its unit in the stub class only where the peer's statement there names it.
- A side names a unit only within an open it judges covers it, in no class above the one the open gives it, and never on the peer's word alone.
- A size, list or name page within an open the sender does not hold at a level that may name each unit there is malformed at a receiver that can tell; a reader-class thing unit needs read. Bytes: spec/wire.md §11.2 Units.
- **Held-set log**: each node keeps, at positions of its own, one entry per unit it syncs and one per thing it wants.
  - A unit's entry is at the position of the latest change of how the node may name it: the unit entering its sync set, its class there moving, or the sharing points the node judges cover the unit's thing moving.
  - A wanted thing's entry is at the position the node came to want it.
  - A unit leaving the sync set, or a thing no longer wanted, leaves the log.
  - A side that stops naming a unit within an open while no connection holds the record, the record holding the peer's statement naming it there, lists that open again once a connection takes the record.
- **Listing**: a side lists an open's units where no record holds them found: an open new on the connection's record, an open on a connection with no record, or a rise to read. It also lists them where its found position there is below what its log still holds.
  - Each side sends its `size`: how many units it may name there, leaving out those it names unasked in the stub class and the kept units it keeps in a blind store.
  - The side with the smaller size lists, the one with the lower Hello challenge on equal sizes. It lists in one empty page where it has none.
  - Whichever side lists, each side names itself the units it names unasked in the stub class and the kept units it keeps in a blind store. A reader holds a kept unit only once a store names it (spec/sync-set.md §2 Kept units at readers).
  - The other side answers each page, in order, with the units of it that it names there, each with its class, or empty where it holds no open there. A unit of the page left out is one it does not name there.
- **Rounds**: each listing of an open on a connection is a **round**, numbered from 1 per sharing point and connection. The two sizes of one round decide who lists.
  - A side beginning a listing sends its size at one past the highest round it sent or read there.
  - A side reading a size of a round past the highest it sent answers with its own size of that round.
  - A size of a round below the highest a side sent or read there is ignored.
  - A side holding no open there keeps none of a round's statements, only its number, and begins the next round once it opens.
  - A round is **found** at a side once the answers to its pages and to the list are read. The peer's statements there are then those of the round: its list or its answers, and the units it named itself in the round.
  - Each side's **found position** there is its log's position when it began naming.
- **Changes**: once a round is found, each side names within the open, in log order, the units of the entries its log holds past its found position there. Each unit goes with its naming there now: its class, or gone where the side names it there no more and the record holds the peer's statement naming it there.
  - On a connection a side names each change as it is logged.
  - The other side answers each page. The found position rises to a page's end once its answer is read and every page before it was answered.
- **Asks**: the peer's statements a side keeps of units it does not sync (§3) are its asks.
  - An ask naming the thing unit of a stub is named here once this side syncs it and P covers it (Finding units).
  - An ask naming a kept unit a store keeps in a blind store founds this side's holding of it once this side reads its thing within an open covering it (spec/sync-set.md §2 Kept units at readers).
- **Compaction**: a node may drop log entries (local policy); an open whose found position is below a dropped entry lists again.
- **Cost**:
  - A node keeping k things in a blind store under an open names k units at each listing there, whatever the other side holds.
  - Within an open, a reconnect costs in proportion to the changes on both sides since the pair last met, whatever the sets' size.
  - A listing (first contact, a lost record, or a naming that ended while away) costs in proportion to the smaller side's units there.
  - A change costs one log entry, whatever the peers.
- **Near-identical sets** (required; no mechanism is specified yet, and nodes list): two nodes meeting with no record of an open within which both may name many units, few of them held by one side only, must find their shared units at a cost in proportion to the cheaper of the smaller set and their difference.
- **Wanted**: a node names each thing it wants by address, once per record, outside any open, as an entry of its held-set log (bytes: spec/wire.md §11.2 Wants). It wants a strong target or a roster holder whose record it lacks (spec/sync-set.md §2), and a locator's target (spec/links.md §5 Redeeming a locator).
  - A name counts once its Wants is answered. One unanswered when its connection ends is named again on the record's next connection.
  - A peer syncing the wanted thing's thing unit, read or as a stub, answers with a Found: a sharing point and the thing's record chain up to its first sharing point by its view, its mint admin first. A node keeping the thing in a blind store is such a peer.
  - The chain is cut to what fits the message: the asker follows the last thing named as a stub and learns the rest from its record blobs.
  - The peer answers on its own word: with an open on the connection that it judges covers the thing in the stub class; else, where the public holds a role on the thing by the role parts it holds, with that first sharing point. A thing the public reads may be a sharing point no open of the asker covers until the asker follows it.
  - What the asker proved counts for nothing.
  - The asker follows the sharing point named with the chain. The thing unit is then shared within an open of it, in the stub class at the asker.
  - The asker uses the chain only to pick which secrets to try on the thing's record blobs and role entries.
  - The asker follows the chain's things as stubs while it wants the thing, and holds the thing by its role once its record arrives (spec/sync-set.md §2). A false chain costs stubs followed until the record arrives.
  - A peer keeps each wanted thing named in the record until a Found answering it is acknowledged (Ok) or the asker names it no longer wanted. It answers once it can; one unanswered when its connection ends is answered on the record's next connection.
  - A peer with neither such an open nor a public role on the thing answers nothing until one holds.
- **Admissible** credentials of P at a node are computed per connection from what it holds, never on a peer's word, in two lists: those it **shows** (its filter, §5) and those it **tests** (its Hits).
  - It shows the sync proof of each sync epoch and the read proof of each read epoch of P whose secret it holds, and its head claim keys of P.
  - It tests the read and sync proofs it holds of P, newest first.
  - While none of those proofs is of a current epoch at the source (spec/sync-store.md §6 Walk), it also tests the claim keys at the source's head of every thing whose read or sync keyset it holds (spec/sync-store.md §3 Claim key), whichever roster names it.
  - It tests the public's claim key at the source's head too, where it redeems a locator naming P (spec/links.md §5 Redeeming a locator), holds the public's grant on P, or follows P without reading it.
  - A sharing point is still followed with no credential shown, so its arrival and each head move go out as a filter generation.
- **What a request is answered**: every request or item naming a unit S (Delete, Deposit items, Pull joins, Fetch, Want) is answered as for a unit the node does not hold, unless S is shared on the connection.
  - A Head naming P is answered so too, unless P is open there, the peer has a proven role on P (§2), or the public holds a role on P by the role parts this node holds (in some reading, spec/sync-store.md §3 Readings): its own grant, or through holders.
- **Source**: a **source** of S is a peer sharing it. Its **class** is what the peer does with S, as the peer declared it:
  - of a kept unit, a **store** source keeps it in a blind store, so this node may Delete and deposit there (spec/sync-store.md §6); a **reader** source reads its thing;
  - of a thing unit, a **reader** source reads the thing; a **stub** source follows it as a stub, or names it so (spec/sync-set.md §2 Stubs).
  - A node keeping the thing in a blind store is a stub source of its thing unit.
  - A stub source is served the thing's role entries alone (spec/sync-streams.md §4) and is neither deleted at, deposited at nor sent a list (spec/sync-set.md §2 Stubs).
  - A thing unit either side names in the stub class within an open is a stub at both there.
  - A member's classes are those of the opens it is shared within that name it in no stub class, where there are any.
  - A side declares its own class when it names S (Finding units) or answers it, from how it holds S now (spec/sync.md §3) and what the open gives it. Which credential opened the open says nothing of the class.
  - A class that moves is a change of its naming, stated as any (§6 Positions).
- Per-sharing-point walk state (spec/sync-store.md §6 Walk) exists on a connection exactly while an open of P there shares a unit with a store source. A node keeping units in a blind store walks and registers nothing.

## 5. Filters, testing and Offer
Each side shows beacons of its credentials in a filter and tests its own credentials against the peer's filter; a Hit and its answer open a sharing point both ways.

(bytes: spec/wire.md §11.2 Beacons, Offer, Shared, NoRecord, HeadMoved)
- **Beacon**: `BLAKE3(key = kdf("beacon", match, P), r)`, P the sharing point's tid, `match` the credential's value (the sync proof, the read proof, or the raw claim key). A filter entry is the first `f` bits of a beacon, `f = ceil(log2(n)) + 8` for a whole filter of n entries.
- **Filter**: a filter of beacons of the shown credentials goes to each connection, whoever the peer proved. Each entry matches only a credential.
  - A side sends one generation at a time, the next after the last is answered. An Error or an Offer answering a generation refuses it. A refused generation is followed, after `resync_ms`, by a whole one.
  - The first generation is whole. Later ones are additions of the sharing points whose credentials changed, sent also when they add no entry, on `base`: the last generation the peer acknowledged, on this connection or an earlier one of the record.
  - A whole generation replaces additions once they pass its entries.
  - On a connection with a record, the first generation is additions, on the last generation the peer acknowledged, of the sharing points whose `changed_at` is past `acked_pos`, sent even when there are none. It is whole where the peer acknowledged no generation of the record.
  - After a generation never acknowledged (its answer lost with a connection), additions go on the last acknowledged generation, and the entries counted toward the next whole one are the greater of the two generations' counts.
  - After a whole generation at another width or entry count than the last acknowledged, the next is whole.
  - A receiver takes additions on their base or on a later generation of the peer's it holds. On a later one, additions at another width or past its entry count are answered as on a base not held.
  - The receiver keeps the peer's latest filter in the record. One that does not fit `RECORD_BUDGET` is tested and kept for the connection only: the peer's next additions on it name a base not held, answered 13, and a whole one follows.
  - Nothing is ever removed from a stored filter.
- **Testing**: a side tests the beacons of its tested credentials, for the sharing points whose `changed_at` is past `acked_pos`, against the peer's latest filter. It Hits for each credential an entry matches, strongest first; an entry may be a false positive.
  - It tests at each filter arrival, before acting on later messages; at each change of what it holds; and after an unanswered Offer is answered. It keeps at most one Offer unanswered.
  - At a filter arrival it also tests each sharing point whose tested credentials' beacons the arrival's new entries may show. Every addition is a new entry, whatever values the filter held.
  - `acked_pos` rises, durably in the record, only with no Offer unanswered, to the lower of the position the peer's last acknowledged generation reached and the position tested.
  - **Re-marking** P for a record lowers its `acked_pos` and tested position below `changed_at(P)` and makes a test due; no other record changes. P is re-marked for a record by the close of P's open here; by another record of the pair going with P open in it (§3 One record per pair); by a Head or Hit of P unanswered, or a test of P due, when its connection lets the record go; and by a HeadMoved of P.
  - A sharing point this node does not follow has no `changed_at`: re-marking it changes nothing.
  - A tester Hits P only where it holds no open of P at that level, or holds an outdated one (§6) and the credential is of the head here. It knows the credential the peer opened P by: the one it Hit with.
  - A tester never Hits by a credential spent in the record (§6 Served out).
  - A Hit that opened nothing here, its credential no longer admissible, is tried again on that connection only once something re-marks P or moves `changed_at(P)`.
  - A side not keeping P in a blind store asks a peer Head of P (spec/sync-store.md §6 Head) where that peer refuses its Hits of P in an Offer and accepts none, or where a test there sends no Hit of P while the side tests a claim key of P or holds no head of P. It asks once per change of P here and once per HeadMoved of P from that peer. A holder behind the peer's head computes its claim keys at that head.
  - A node holding no secret of P's thing and no head sync key to claim at takes a change of the things whose claims it tests (§4 Admissible) as a change of P here, moving no `changed_at`.
- **HeadMoved**: when its head of P or its head claim keys of P move, its first head included, a node sends HeadMoved naming P on each connection where P is not open and the peer is answered Head (§4 What a request is answered). A connection taking a record is sent one so for each P it holds a head of whose `changed_at` is past the record's `acked_pos`.
  - A node receiving HeadMoved for a P it follows and does not hold open there re-marks P for that connection and may ask Head again.
- **Offer**: carries Hits, and Deposit items (spec/sync-deposits.md §1), at any time once the connection runs its shared set (§3). A refusal of a Hit is one code (14), never a reason. Deposit items are answered with their own codes (spec/sync-deposits.md §1).
- **Hit**: `BLAKE3` keyed by `kdf("beacon hit", match || P)` over the concatenation, as for Resume (§3), of a side byte (0 the dialer, 1 the listener), the listener's static key, the dialer's Hello challenge, the listener's Hello challenge and the beacon. It names no unit and is bound to its sender's side and this connection.
  - Its **answer** (`Shared`) carries a tag keyed `kdf("beacon reply", match || P)` over the same concatenation with the replier's side byte.
- **Proof** a Hit carries of its credential (§4): for a sync or read proof, the Hit itself, keyed by the proof; for a claim key, an open signature by it.
- **Proof** an answer carries: for a sync or read proof, its tag, keyed by the proof; for a claim key, an open signature (`sig`) by the sync key of the replier's head. A side accepts a claim key's Hit only while it holds that head's sync secret.
- **Opening**: each side opens P on its own proof (§4), whole or outdated by the one open rule as it judges the credential against the epochs it holds.
  - The receiver opens P on a Hit that is a credential its filter to this peer shows, carries its proof and is not spent in the record (§6 Served out). The session learns of the open before the answer goes.
  - The tester opens P on the answer's valid tag or signature while its credential is still admissible: by a sync or read proof whole or outdated as its epoch is current here or not, by a claim key whole.
  - One Hit and its answer open P both ways, and each side states its open (§3 Statements).
  - A Hit accepted on an open whole here at that level or above, its units needing that level served whole too (below), leaves the open as it is.
  - A Hit accepted on an outdated open replaces the open's credential in place, nothing else moving, where the new credential is of the head here (whole again) or, at the open's level, of a newer epoch than the open's (outdated at it, §6). Any other leaves the open as it is.
  - A credential below the open's level replaces it in place under the same conditions, the open keeping its level. The units the open names that need that level, such as a thing unit both sides read, stay served what the replaced credential serves them, judged again as an open by it is (§6: whole again once it is of the head here): a credential serves no unit above its own level.
  - A tester whose head here moved past the credential the peer's open is by Hits its head credential below the open's level too.

## 6. Outdated opens and positions
An open stays whole while its credential is of the head here, serves only what supersedes its credential's epoch while outdated, and closes once its credential is no longer admissible or its peer is served out.

- **Judging**: each side judges its opens, and its naming within them (§4 Finding units), whether or not a connection holds the record:
  - at each change of what this node holds that touches them: credentials, head, sync set;
  - at each change of who its peer may be (§3), what its record names moving at a take.
- A connection taking a record judges nothing that did not change.
- A change of an open or of a naming is a statement (§3 Statements); nothing else moves the shared set.
- **Whole**: an open stays whole while its credential is admissible and of the head here.
- **Outdated**: an open is outdated while its credential is admissible and not of the head here: the head moved past its sync key or past the one its claim was bound to, or a superseded epoch's proof opened it.
- An outdated open stays open and serves only the superseding entries of its credential's epoch e. For a claim key, e is the epoch of the head sync key its claim was bound to.
- An outdated open whose credential comes back to the head is whole again.
- **Superseding entries** of e, judged per entry from what this node holds now, in any of P's readings (spec/sync-store.md §3 Readings):
  - of a unit of P: each entry of a body of a rotation commit superseding e, and each certificate blob (spec/crypto.md §4) whose certificate epoch is a sync epoch such a rotation supersedes, directly or through earlier rotations;
  - of any other unit: none.
- Each superseding entry is wrapped under an epoch a holder of e holds (spec/crypto.md §4 Who wraps under what).
- A node does not serve an entry it cannot judge so, one it does not open.
- **Closing**: an open closes when its credential is no longer admissible, when this node no longer follows its sharing point, or when the peer states it closed (P is open only while both sides hold it, §4). A close the peer states before answering this side's statement of an open made on the peer's Hit closes nothing.
- **Served out**: an outdated open closes once both hold:
  - no thing the peer proved holds a role on P by the role parts this node holds, in any reading. A node keeping P in a blind store cannot tell, and keeps the open;
  - each outdated member shared within it was served out: the peer reported applied (spec/sync-streams.md §4 Reports) a message telling it outdated at what it is served now, and every entry served it since, with no join of it under way or due.
- A join of a member is due after it was told outdated again, or told an entry served it as not held, until a join from where it stands merged.
- The credential of an open closed served out stays in the record as **spent**. A spent credential opens P nothing on that record (§5) while it stays admissible and not of the head here and what decides its superseding entries is as it was when the open closed: the rotations superseding its epoch, the sync epochs they supersede, and the commits whose certificate epoch is one of those. Otherwise it goes from the record and P is re-marked (§5 Testing).
- **Outdated member**: a member is outdated while no open it is shared within (§4 The shared set) serves it whole: each such open is outdated, or its credential is below a level the unit needs (§5 Opening).
- An outdated member is served, of the open of its own thing alone (spec/sync-streams.md §4 Outdated members), the superseding entries of the epoch it is outdated at.
- Where that open's credential is a claim key, an outdated member is also served each entry whose claim blocks carry that claim key (spec/sync-store.md §3): the entries boxing the holder it proves.
- What an outdated member is served depends on what each entry is, never on where or when this node logged it.
- **A peer that is no one**: a record whose peer is no one shares nothing once no connection holds it; while one does, that session's proofs count. Its peer is no one where who it may be (§3) is no one, its record naming a thing; it never resumes the record.
- **Positions**: where a member stands in its source's log is the requester's own stored position (spec/sync-streams.md §4), durable while S is a member there.
  - A unit that stops being a member keeps its position and what its source showed of it (presence, head and refusals, spec/sync-judgement.md §4) while that connection lasts, and joins from it if it is a member again there (Incarnations).
  - When the connection ends, a restart included, both go for each unit no longer a member.
  - A side that stops holding S keeps nothing of it.
- **Incarnations**: a stored position and what a source showed (spec/sync-judgement.md §4) are tied to the listing they were read from: S's log at that source, served in the class S was shared in. Whatever ends that listing drops both, S a member then or not, and S joins from the start there; a restart ends none. An acknowledged statement counts only against the record incarnation it was taken under.
  - **Of the record**: a record position the peer names at Resume that is not of this side's record (§3 Record position) shows the record older than what the peer was told: restored from before it, or a copy. The record counts as lost: a listener answers as holding no listed record, and a dialer drops it and closes the connection. The pair's next connection is a first contact.
  - **Of S's log at the source**: S's began event (spec/sync-streams.md §3) read outside a listing of S from the start, and a reply from the start (it may stand on another history of the source's log: a store restored or copied, a log trimmed past the position), each end the listing at that source.
  - **Of the class** (spec/sync-streams.md §4: a stub is served S's role entries alone, a node keeping S in a blind store only what it takes): a change of a side's own class of S ends its listing at every source; its class declared at one source rising from the stub class ends it at that source, whether S stayed shared there or left and is shared again.
