# Sync: connections and opens
> Summary: Whom a node dials, what a peer proves (its key actors, by signature), what it is served as, the shared set (naming, wanted things, answering, finding), the record that makes a reconnect cheap, and what a party whose role ended is told.

**Principle:** a peer is served a thing as the grants the serving node holds give the key actors the peer proved on this connection. Who dialed, and what a peer was served before, prove nothing.

## Properties
- **A revoked party gets nothing new**: a node holding a revoke, at any depth, serves the revoked party nothing of what it lost but the write that ended its role, and of an actor what anyone is served.
- **Whoever has a role gets in**: every node that holds a peer's grants serves it, and a peer whose grant a node lacks hands it over (§4 Naming, §6 Show).
- **What a stranger learns**: of a thing it has no role on, only what a node not holding it would answer. An actor's permissions unit is anyone's.
- **What a peer learns** of this node: its transport address (a relayed peer too, spec/sync-transport.md §3), the node root it proves, and the addresses of the things and actors it names. An address is the same towards every peer, but tells only who knows the tid what it is. The permissions units a peer can name show it which actors that node root has roles on.
- **A node wanting a thing tells nothing of its grants**: it names beside it every actor it acts through, whether or not that one has a role there.

## 1. Connections
- **Where to dial**: the `dial.0` entries of the things the node reads (spec/sync-set.md §1), the peers a link or locator names (spec/links.md §2 First contact, §5), configured addresses, and the nodes discovery finds (spec/sync-transport.md §4). They order the dials and never filter what is served.
- **Whom to dial**: a node dials these within `max_peers` (local policy), which counts only the nodes it dialed that share something with it. It never dials its own key, nor a node it is connected to under another key.
- **Keep or close**: the dialer closes a connection that shares nothing: no unit but by Answering alone (§4), nothing either side sent still unanswered, no other message come between a Ping it sent after that and the Pong, and no link or locator being redeemed that names the peer. A listener closes none for sharing nothing.
- **Redial**: a node dials again no sooner than `REDIAL_MS` (local policy) after its last dial of that peer, and one that shared nothing only after a change that could make it share something. A new address, or a link starting to be redeemed, dials at once. It tries every address it knows of a peer in turn, and no peer due waits for ever behind others. **Dial timeout**: a dial not up within `DIAL_TIMEOUT_MS` (local policy) has failed.
- **One connection per pair**: two connections are of one pair where the peer proved the same node root on both, or both found the same record (§5). One stays, the same at both ends:
  1. where one side dialed both, the one it dialed later;
  2. else the one of better rank (spec/sync-transport.md §1);
  3. else the one of smaller `BLAKE3(key = r, dialer challenge || listener challenge)`, `r` each connection's pair key.
- **Policy**: which nodes a node dials, proves itself to and syncs with is its user's choice (local policy). By default it does all three with everyone above.

## 2. Proofs
- **Proof** of a key actor k: k's signature over both sides' challenges and the listener's transport key (spec/wire.md §11.2). For the node's own key actor it comes with the node root's creation record, which names k. It claims no role: the verifier reads that from the grants it holds (§3).
- After the Hellos the dialer proves the key actors it holds (Prove), then the listener (Proved): its node's first, then by ascending ID. The verifier stops at the first proof that does not verify; those before it stand.
- A side that comes to hold another key actor sends Prove again with all its proofs, which replace the earlier ones. The Proved to it carries none.
- **The public** needs no proof.

## 3. What a peer is served as
- A peer's **role** on thing T is the best effective role (spec/permissions.md §1.7) on T of the key actors it proved and the public, by the grants the node holds now, at its own clock. A node keeping T in a blind store takes the best over its readings (spec/sync-store.md §3).
- Sync or above gives T's grants whole and its kept unit; read or above, its thing unit too.
- A request naming a thing the peer has no role on is answered as for a thing not held (but see §6).
- What a node does with what a peer sends never rests on the peer's role, only on what the data proves.

## 4. The shared set
A unit is **shared** on a connection while both sides name it in fitting classes. Each side computes this from the two sides' statements alone; a request naming any other unit is answered as for one not held.

- **Naming**: what a side names to a peer, and as which **class**:

  | class | units | to whom |
  |---|---|---|
  | **reader** | the thing unit of each thing it reads | a peer with read or above there |
  | **reader** | each kept unit it holds of a thing it reads | a peer with sync or above there |
  | **store** | the kept unit of each thing it keeps in a blind store | a peer with sync or above there |
  | **wanted** | the thing unit of each thing it wants (spec/sync-set.md §2 Wanted) | every peer |
  | **open** | the permissions unit of each actor it syncs | a peer to which it names a thing that reaches the actor; one to which it names a wanted thing, where it acts through the actor; one that names it |

- **Fitting**: a thing unit named by two readers; a kept unit named by readers and stores in any mix; a permissions unit named by both; a wanted thing with whichever unit of it the other side names.
- **Source**: a peer sharing a unit, a **reader** source or a **store** source by its class there.
- **Wanted**: of the unit of a wanted thing the asker pulls and is served the role entries alone. Once they give it a role it names the thing as it then holds it. If they give it none, it wants the thing from that peer again only when its grants change. An actor it knows only by a wanted thing's grants, and does not act through, it names to that peer only in answer.
- **Answering**: a permissions unit shared only because the peer named it, or beside a wanted thing, is served and pulled as any, but nothing waits for that peer: no pass (spec/sync-status.md §1), judgement or fetch another source could answer. It keeps no connection open once read to its end, and no record. So anyone who knows an actor's tid gets its permissions unit and holds nobody up.
- **Statements**: a side states each change of what it names in the step that makes it, before it acts on anything more. The peer answers each page with the units of it that it names too, each with its class; one it leaves out it does not name. A unit whose last statement was not answered is stated as named no more before it is named again, so that a unit is shared anew at both ends or at neither (Positions, §5).
- **Finding** what two nodes with no record share:
  1. Each side names its wanted things, with the permissions units that go beside them.
  2. Each sends its size: the number of units it may name to the peer as reader or store.
  3. The side with the smaller size lists those units, at equal sizes the one with the lower challenge; the other answers.
  4. The other then names the kept units it keeps in a blind store that the list left out, as their reader may hold them only for a store that names them. Each side names the permissions units that go with all it may name to the peer, those the list left out included.
  5. From then on, changes only.

  One finding is a **round**, numbered from 1 on each connection. A side begins one by sending its size under the next number; a size of a higher round than a side sent is answered with its own. Statements and sizes of earlier rounds count for nothing.
- **Cost**: finding costs in proportion to the smaller side's units, a reconnect to what changed on either side. Two nodes with near-identical large sets and no record must find the difference in proportion to it (required; no mechanism is specified yet).

## 5. Records
Two nodes that each proved a node root to the other keep a **record** of each other, so that a reconnect costs only what changed. It decides no role.

- **Pair key** `r`, 32 bytes known to the two alone, finds the record. After the proofs the dialer sends Resume: a fresh nonce and, for each record it holds of the node root proven, latest first, `BLAKE3(key = r, "resume" || listener transport key || dialer challenge || listener challenge)`. The listener answers `BLAKE3(key = r, "resumed" || ...)` of the first it holds, else none.
  - On no match both make a record with `r = kdf("pair key", dialer nonce, listener nonce)`: the listener before its answer goes, the dialer when it reads it.
  - Where either side proved no node root the dialer sends NoRecord, no record is kept, and the pair key is `kdf("pair key", dialer challenge, listener challenge)`.
- **A record keeps**: the key actors the peer last proved; both sides' latest statements, and which of this side's were answered; for each shared unit the cursor and what the source showed (spec/sync-streams.md §4, spec/sync-judgement.md §4-§5); and the record positions. A connection taking a record starts from these and first states every change since. A node that cannot tell the changes finds again (§4).
- **Record position**: `[incarnation, count]`, moving at each write the peer's copy rests on. Incarnations are 16 random bytes, drawn at the first such write after a store start. Each statement and answer carries its sender's position, and at Resume each side names the latest it has of the other's. Where a side is told a position its record never had, or is not told one it gave, as after a store was restored, both drop the record and find again.
- **One record per pair**: when a connection takes a record, every other of that node root goes. Past `RECORD_BUDGET` the least recently used go. Nothing else is kept of a peer.
- **Who the peer may be**, while it is away, is the key actors its record names, with the roles the grants held now still give them.
- **Positions**: a cursor of a unit is tied to the source's log of it in the class it was shared in. It is dropped, and the unit read from the start, when either side's class of the unit changes, when the source began holding the unit again, or with the record. A unit no longer shared keeps its cursor while the connection lasts.

## 6. A role that ended
A party that lost a role must hear of it, and a party refused by a node that lacks its newest grant must be able to show it. Both messages carry role commits, judged as any role commits are.

- **Telling**: a peer that names, wants or shares T, and whose role on T an applied write ended or took below read, is sent **Ended**: that write, what it names (spec/commits.md §2 Basis) and what these link, and nothing else of T. A shared unit is ended so before the statement that it is named no more. A peer that never had a role is told nothing.
- **Show**: a side refused a thing T it holds, on which its grants give it a role and the peer one by more than the public, sends **Show**: the role commits of T that give it its role, those that void the writes held against it, and what they name, nothing newer. It is refused when the peer's answer leaves T out, states T no more, answers a request as not held, or sends an Ended that does not end its role here.
  - The peer takes them and judges again.
  - Each is shown to a peer once. A name page with no names follows it, and once that is answered it counts as shown; else it is shown again on the next connection.
- **Passing it on**: a node that finds its own role on T ended or below read goes on sharing T until every peer it shares T with was sent the write that ended it, as a Show or with the actor's permissions unit.
