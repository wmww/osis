# Sync: connections and opens
> Summary: Whom a node dials, the one actor each side shows on a connection, node names, what the two have in common, what a peer is served as, the shared set (naming, wanted things, finding), the record that makes a reconnect cheap, and what a party whose role ended is told.

**Principle:** each side of a connection is one actor, and what is said there is what those two actors know of each other. A peer is served a thing as the grants the serving node holds give the actor it showed.

## Properties
- **A revoked party gets nothing new**: a node holding a revoke serves the revoked party nothing of what it lost but the write that ended its role. One that goes by a succession serves whoever shows the replaced keys nothing but the key unit and the successions.
- **Whoever has a role gets in**: every node that holds a peer's grants serves it, and a peer whose grant a node lacks hands it over (§6 Show).
- **What a stranger learns**: of a thing neither it nor the public has a role on, only what a node not holding it would answer; only if it knows a node's name, which actor is found there, and whether a thing of that actor's side names an actor whose ID it knows; and only if it knows a node's dialable key, that the node is on its LAN, and who there dials it.
- **What a peer learns** of this node: its transport address (a relayed peer too, spec/sync-transport.md §3), the one actor it shows, that actor's node name, and the addresses of the things and actors it names there. The transport address is the same for all of a node's actors. No message says that two of them are one node's.
- **A reader of the public's** is known to nobody: who serves a thing to a node that has a role there as the public alone is shown none of its actors for it, but where the two share a thing that names it.
- **The node's own actor** is shown only to who has a role on a thing that one has a grant on, or had one while it did.

## 1. Connections
- **Where to dial**: the `dial.0` entries of the things the node reads (spec/sync-set.md §1), the peers a link or locator names (spec/links.md §2 First contact, §5), configured addresses, and the LAN (spec/sync-transport.md §4). They order the dials and never filter what is served.
  - An address says where its transport key is: every name known with that key is looked for at each address of it, whoever gave either.
  - An entry, and a link's peer, gives a node name (§2) with a transport key and addresses. A configured address may be given with a name too. Without one, and on the LAN, it is an address for the names known with its key; a key with none is not dialed.
- **Whom to dial**: a node dials these within `max_peers` (local policy), which counts only the transport keys it dialed that share something with it and its dials under way. It never dials its own key. It dials a name whose actor it does not know, one it redeems a link or locator at, and one where an actor of its own is to be shown (§2 Whom to show) and is on no connection to that name yet: one the other side dialed counts where it showed the actor this node found at that name.
- **Keep or close**: the dialer closes a connection that shares nothing: no unit but by Answering alone (§4), nothing either side sent still unanswered, no other message come between a Ping it sent after that and the Pong, and no link or locator being redeemed that names the peer. It closes one on which it showed a link's L once it redeems that link no more. A listener closes none for sharing nothing.
- **Redial**: a node dials an address again no sooner than `REDIAL_MS` (local policy) after a dial of it that failed, whatever name it was for, and a name no sooner than `REDIAL_MS` after the last dial that showed the same actor there or found nobody; one that shared nothing only after a change that could make it share something. An actor not shown at a name before, a new address, or a link starting to be redeemed, dials at once, and once more where a dial under way as it started ends with nobody found there or shown. It dials every address it knows of a peer's key at once, as far as `max_peers` lets it, the longest undialed first but for one that last came up; the first that comes up serves, and the dialer ends its other dials of that key. A dial beside another of its key ends where a due key has none and no room. No peer due waits for ever behind others. **Dial timeout**: a dial not up within `DIAL_TIMEOUT_MS` (local policy) has failed.
- **One connection per pair**: two connections are of one pair where this side shows the same actor on both and the peer the same actor under the same node name, its proof standing on both, or both found the same record (§5). So nobody closes a connection by claiming its actor. A node may so hold several connections to one node, each with other actors. One stays, the same at both ends:
  1. where one side dialed both, the one it dialed later;
  2. else the one of better rank (spec/sync-transport.md §1);
  3. else the one of smaller `BLAKE3(key = r, dialer challenge || listener challenge)`, `r` each connection's pair key.
- **Policy**: which nodes a node dials, proves itself to and syncs with is its user's choice (local policy). By default it does all three with everyone above.

## 2. Who a side is
- **Node name**: a node has a name for each of its actors F, `kdf("node name", s, F's ID)`, s a secret seed of the node that never changes. It stands for this node as F, in `dial.0` entries, in links and here. Two names of one node tell nobody that they are.
- **A node's actors** here are its own, each actor of which it holds the read keys, and the actor L of each link it is redeeming (spec/links.md §2).
- **Proof** of an actor F: signatures by the keys of level read of each current set of F the prover holds (spec/actors.md §3), over the verifier's challenge and the listener's transport key (spec/wire.md §11.2). It claims no role.
  - It **stands** while each of its signatures verifies and it passes every set of F the verifier goes by, as a commit made now would at level read (spec/actors.md §4.2); at a node keeping the thing asked for in a blind store, any current set.
  - A listener looks at none of an actor that no thing names beside the one it showed: it stands for nothing, false or not. What came of it would else tell that the node holds that actor's keys, for another of its own.
  - One by keys the verifier does not hold yet stands once F's key unit came and it does. Until then the last that stood on the same connection counts for as long as it stands. One whose signatures are false closes the connection.
- **Exchange**, after the Hellos:
  1. The dialer sends Seek: a tag for the one name it looks for there, of those known with the dialable key it dialed. A listener sought by two would see that whoever it is then shown knows both.
  2. The listener answers Found where the tag is of a name of its own, with a tag of its own that shows it knows the name, and a proof of that name's actor; or with none. The dialer closes on none, and on a tag of another name. On the LAN either counts as a failed dial of that address and says nothing of the name: whoever knows a dialable key can announce it.
  3. The dialer sends Prove: a proof of one actor (Whom to show), with its own node name for it. The name is its sender's word: it only finds records and pairs.
- **Whom to show**: a dialer redeeming a link found at a peer of that link shows L, and one following a locator the actor it redeems it as. Any other checks that the listener's proof stands and shows an actor I of its own, J being the listener's and none of its own, where I has or had a role on a thing while J did, by the grants held (§6: whoever lost a role hears of it), or J has one and a grant to I counts for nothing there (whoever lost a race of joins hears how it ended), and I is the public only for a thing on which no other actor of the node's does; but none that joins the side of another such actor (§3 Sides), and that is on no connection to that name yet. So one whose role ended is shown nobody granted later. With none to show it closes.
  - Where the listener's proof is by keys the dialer does not know as J's, or by replaced ones, the dialer shows nobody yet and sends NoRecord (§5). There whoever lacks J's newest keys takes J's key unit from the other (§4 Naming). Once the proof stands the dialer goes on as above.
- **As the public**: a proof of it shows nobody. So nothing is given for it but what everybody has, and a node calls itself by another name as it at each peer, `kdf("node name", s, that peer's node name)`: whoever knew one could else pass for it there, and two peers would know a reader for the same. No node is found as the public: on a Found that proves it the dialer closes.
- **One actor**: a side never shows a second one on a connection. When its actor's keys change it sends Prove again, which replaces its earlier proof.
- **Replaced meanwhile**: where the peer's proof stood on a connection that runs its shared set, and a succession the verifier comes to go by ends that, the verifier sends the peer each succession its keys do not pass, as an Ended (§6) on the actor, and after these a name page with no names. Until a proof of the peer's stands again it serves, asks and states nothing there and leaves what the peer sends unread but for proofs, and what the two share stays as it is. Once the peer answered every page it was sent and proved no key that stands, its side is the public alone, and the connection goes on so.

## 3. What a peer is served as
- **Sides**: X's side and the peer's start as the actors I and J they show, while the proofs stand; the public is of the peer's always, with no proof, and of a node's own where it shows it. Where an actor of each side has a grant of read or above on one thing, those of that thing's own actors join both sides whose record opens to that thing (spec/actors.md §7). Nothing else does: an admin of a thing may name any actor there, and one that is not the thing's would else be lent to whoever shares it. Both ends come to the same sides where they hold the same grants.
- A side's **role** on thing T is the best that T's grants give an actor of it, by the grants the node holds now, at its own clock. More than read counts as read. A node keeping T in a blind store takes the best over its readings (spec/sync-store.md §3).
- Sync or above gives T's grants whole and its kept unit; read or above, its thing unit too.
- A request naming a thing the peer's side has no role on is answered as for a thing not held (but see §6).
- What a node does with what a peer sends never rests on the peer's role, only on what the data proves.
- **Said there**: a node signs a Delete on a connection only as an actor of its side, and names, shows and tells of nothing there but as §4 and §6 say.

## 4. The shared set
A unit is **shared** on a connection while both sides name it in fitting classes. Each side computes this from the two sides' statements alone; a request naming any other unit is answered as for one not held.

- **Of a side**: a thing T is of this node's side on a connection where T's grants name an actor of that side; or, where the node wants T, where that side has a role on a thing the node holds that names T by a strong; or, where the public has a role on T, where that side and the peer's both have one on such a thing; or T is the target of a link or locator redeemed as an actor of that side.
- **Naming**: of the things of its side, and no others, what a side names to a peer, and as which **class**:

  | class | units | to whom |
  |---|---|---|
  | **reader** | the thing unit of each thing it reads | a peer whose side has read or above there |
  | **reader** | each kept unit it holds of a thing it reads | a peer whose side has sync or above there |
  | **store** | the kept unit of each thing it keeps in a blind store | a peer whose side has sync or above there |
  | **wanted** | the thing unit of each thing it wants (spec/sync-set.md §2 Wanted) | every peer |
  | **open** | the key unit of each actor that a thing's grants name | a peer to which it names that thing as reader or store; as wanted, only in answer |
  | **open** | the key unit of each of a thing's own actors (spec/actors.md §7) | a peer to which it names that thing's thing unit: a store told of it beside the thing would learn whose actor it is |
  | **open** | the key unit of the actor it shows | every peer |
  | **open** | the key unit of the actor the peer shows, whether or not its keys are known here | that peer, where the grants of a thing of this side name that actor, or this side sought its name |

- **Fitting**: a thing unit named by two readers; a kept unit named by readers and stores in any mix; a key unit named by both; a wanted thing with whichever unit of it the other side names.
- **Source**: a peer sharing a unit, a **reader** source or a **store** source by its class there.
- **Wanted**: of the unit of a wanted thing the asker pulls and is served the role entries alone. Once they give it a role it names the thing as it then holds it. If they give it none, it wants the thing from that peer again only when its grants change.
- **Answering**: a key unit shared for no thing that both name as reader or store is served and pulled as any, but nothing waits for that peer: no pass (spec/sync-status.md §1), judgement or fetch another source could answer. It keeps no connection open once read to its end, and no record.
- **Asked for in vain**: a key unit a peer names, and that is not to be named to it, is answered as one not held. An actor's keys are no secret to who knows its ID (spec/actors.md §1), but whom a node deals with is.
- **Statements**: a side states each change of what it names in the step that makes it, before it acts on anything more. The peer answers each page with the units of it that it names too, each with its class; one it leaves out it does not name. A unit whose last statement was not answered is stated as named no more before it is named again, so that a unit is shared anew at both ends or at neither (Positions, §5).
- **Finding** what two nodes with no record share:
  1. Each side names its wanted things, and the key units of the two actors shown. It states as named no more each unit of its side on which a role of either side ended, and tells the write that did (§6).
  2. Each sends its size: the number of units it may name to the peer as reader or store.
  3. The side with the smaller size lists those units, at equal sizes the one with the lower challenge; the other answers.
  4. The other then names the kept units it keeps in a blind store that the list left out, as their reader may hold them only for a store that names them. Each side names the key units that go with all it may name to the peer, those the list left out included.
  5. From then on, changes only.

  A side with a record that finds again sends its size; the other, on a size it did not send its own before, sends it too, and finds with it. Two find so once from where they took the record or agreed on none: a later size or list counts for nothing.
- **Settled**: the first page of a side's own once the two found what they share, or as they resume, is a name page, one with no names where it has nothing to state. The peer's answer to it says that it stated all it had to until then.
- **Cost**: finding costs in proportion to the smaller side's units, a reconnect to what changed on either side. Two nodes with near-identical large sets and no record must find the difference in proportion to it (required; no mechanism is specified yet).

## 5. Records
Two nodes that each showed an actor to the other, by a proof that stands, keep a **record** of each other as these, so that a reconnect costs only what changed. It decides no role.

- **Pair key** `r`, 32 bytes known to the two alone, finds the record. With its Prove the dialer sends Resume: a fresh nonce and, for each record it holds of the two actors shown and the listener's node name, latest first, `BLAKE3(key = r, "resume" || listener transport key || dialer challenge || listener challenge)`. The listener answers `BLAKE3(key = r, "resumed" || ...)` of the first it holds of the same two actors and the dialer's node name, else none.
  - On no match both make a record with `r = kdf("pair key", dialer nonce, listener nonce)`: the listener before its answer goes, the dialer when it reads it.
  - Where the dialer shows nobody yet, or L of a link, or the listener refuses the Resume as the dialer's proof does not stand, the dialer sends NoRecord, no record is kept, and the pair key is `kdf("pair key", dialer challenge, listener challenge)`. A dialer that keeps none, but for L, sends Resume on that connection once the two share a thing by a role of each, as the listener has its keys then: once by the same keys. Where the listener takes it, all that the two shared there ends at both, and they begin with the record: what the dialer hears until the Resumed is of what ended, so it answers a request with an Error, takes what is Ended or Shown (§6), and drops the rest. It sends nothing meanwhile. Where the listener refuses it, the connection goes on as it was.
- **A record keeps**: both sides' actors and the peer's node name; both sides' latest statements, and which of this side's were answered; for each shared unit the cursor and what the source showed (spec/sync-streams.md §4, spec/sync-judgement.md §4-§5); and the record positions. A connection taking a record starts from these and first states every change since. A node that cannot tell the changes finds again (§4).
- **Record position**: `[incarnation, count]`, moving at each write the peer's copy rests on. Incarnations are 16 random bytes, drawn at the first such write after a store start. Each statement and answer carries its sender's position, and at Resume each side names the latest it has of the other's. Where a side is told a position its record never had, or is not told one it gave, as after a store was restored, both drop the record and find again.
- **One record per pair**: when a connection takes a record, every other of the same two actors and node name goes. Past `RECORD_BUDGET` the least recently used go. Nothing else is kept of a peer.
- **Who the peer may be**, while it is away, is the actor its record names, with the roles the grants held now still give its side.
- **Positions**: a cursor of a unit is tied to the source's log of it in the class it was shared in. It is dropped, and the unit read from the start, when the unit is shared no more or either side's class of it changes, when the source began holding the unit again, or with the record.

## 6. A role that ended
A party that lost a role must hear of it, and a party refused by a node that lacks its newest grant must be able to show it. Both messages carry role commits, judged as any role commits are.

- **Telling**: a peer that names, wants, shares or shows T, and whose side's role on T an applied write on T ended or took below read, is sent **Ended**: what ended it, what that names (spec/commits.md §2 Basis) and what these link, and nothing else of T. A shared unit is ended so before the statement that it is named no more. A peer that never had a role is told nothing. Who lost its role behind an actor learns it from that actor's key unit: the succession carries its causes (spec/actors.md §7).
- **Show**: a side refused a thing T it holds, on which T's grants give an actor of each side a role, the public's aside, sends **Show**: the role commits of T that give its side its role, those that void the writes held against it, and what they name, nothing newer. It is refused when the peer's answer leaves T out, states T no more, answers a request as not held, or sends an Ended that does not end its role here.
  - The peer takes them and judges again.
  - Each is shown to a peer once. A name page with no names follows it, and once that is answered it counts as shown; else it is shown again on the next connection.
- **What ended a role** of an actor on T: the lowering in force, what struck a grant write that gave it, and each self-revoke of the actor since a standing grant write last gave it one, whether or not it applies: by such a one a party of a fork gives way (spec/validity.md §1.8).
- **Passing it on**: a node that finds its own role on T ended or below read sends what ended it, as a Show, to each connected peer it shares T with or whose side T's grants name. It holds T until each was sent it, and with an own self-revoke among it until that is out (spec/keys.md §12), and so long sends it on each new connection too. While it holds T it sends it where the two find what they share (§4), and to a peer that names or shows it T, if the two share T or T's grants name an actor of the peer's side. Neither side sends the other a write that it had from it. A name page with no names follows, whose answer says the peer has it.
