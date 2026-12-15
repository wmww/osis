# Accounts
> Summary: Accounts as ordinary things: minting, contacts, pairing, removing a node and what the removed node can still do, the account library, the models of connection proofs and leaving, hidden mode and other designs not built.

**Principle: a node is a holder.** An account is an ordinary thing A. Each node acts as its own node thing N, which holds a role on A. Pairing, removing a node and a fork between nodes are an ordinary grant, removal and fork on A. Core has no concept of an account: where the ordinary rules fall short, they are fixed for every holder.

Tess is rethinking the keys and permissions below this (issues/keys-permissions-rethink.md).

## The arrangement
`osis-account` (libs/account) makes it with the `osis` API alone.
- **Minting**: the node mints A with N as mint admin, references it from N's `holds.0`, and names it in N's `settings^.0`. In the same write it mints A's **profile**, with A as admin. A needs no key of its own: one would be held by nobody, or shared.
- **Members**: a node that may pair and remove others holds admin on A. One that may not holds write.
- **Home is A itself**, so what the person makes is minted with admin A and held from A's `holds.0`. A separate home would add a thing and a pointer, and buy only sharing home without the account, which a realm gives.
- **The node thing** holds the node's strong references, and nobody holds a role on it, so they stay sealed. What the account needs to know about a node is therefore an entry on A, keyed by N: `dial.0`, `caps^.0`. Giving A write on N instead would close a ring of keys.
- **Two accounts on one node** that should not be linked need a node thing and a key each.
- **Dialing**: a node dials what the `dial.0` of the things it reads lists. Nodes of one account find each other by A's, contacts by the profile's.
- **"Me"** for a person is the account (`Account::thing`). A node writes as its node thing.
- **Undo is per node**, as it acts on the author's commits. Undo across the account would need the person's writes to name the account, and is not built.

## Contacts
A contact is made by a link (why: notes/keys-holders.md). `Realm::contact_link` gives read on the profile, for one use by default. `Realm::add_contact` redeems it for the other account. One redemption gives each side the other's current keys, so each can grant the other roles.
- It is one way: each side reads the other's profile only after redeeming a link to it.
- A profile names its realm in `realm:of.0`, which any writer of the profile can set. So it is believed only where that realm is a direct admin of the profile.
- An unredeemed link lets whoever holds it read the profile until it is ended.
- Dropping a contact also leaves the link's thing, so no stale role stays behind.

## Pairing
Two texts, carried by whatever means the users have (a QR code, the clipboard).
1. The **offer** holds a single-use link to an empty thing minted for it, A's locator and a one-time secret.
2. The **request** holds the new node's keys, tagged with the secret.
3. The new node joins the offer's link. Only then does the offering node grant it admin on A. So a node that never comes is granted nothing, and nothing of A reaches a node before its grant.

Whoever holds an offer can pair a node of their own with it. It has no expiry: it is good once, while the `Offering` is kept.

A new node gets no record of which commits its pairer saw first. One paired after a backdated fork takes the side the dates give, under which its pairer may not be a member (roles-model: `a_node_paired_with_its_pairers_trust_entries_is_a_member_at_itself`).

A node coming back after removal is paired as a new thing with a new key. Granting the old one again would bring back every write its key made after the removal.

## Removing a node
`Account::remove_node` is one role commit R: the removal with its list, and the rotation of A's roles. It says erase unless the user says otherwise, and drops the node's entries on A and the profile. It returns the account's links that still work, since the removed node keeps their keys.

The rule is the same as for any holder (notes/removal.md). A write of the removed node counts if the remover's list names it or, for plain content, if an addendum says a remaining writer had received it. For an account this means:
- **The remover's own standing is safe.** Its list leaves out every role write of the removed node with which the removal would not apply, or the remover's path would end sooner.
- **On a thing the remover does not hold**, its list names nothing. There the removed node's content stands only by addenda, and its role writes not at all.
- **A write nobody had received** cannot be told from a backdated one. It is discarded, and the app is told. A node still in its owner's hands should be synced first; a lost one is removed at once.
- **Other things learn of R** where it is evidence for a write they hold, with their next rotation, or through A. In a thing only the removed node wrote, served only by blind stores, its later writes show until a node holding R syncs it.

### What the removed node X can still do
H is the remover, B another member that was offline. X has its key and every secret it held.
1. **Writes honestly stamped after R**: invalid wherever R is held. Until R arrives they count, and a writer that compacts meanwhile keeps them for good (issues/snapshot-keeps-late-removed-write.md).
2. **Writes backdated before R**: on no list, so invalid at R's holders. A lying witness can make them count, within what it could write itself.
3. **A backdated removal of H and B**: nodes that held R first keep it. B, coming back, may hear X first and side with X until its user switches. X reads what B encrypts meanwhile.
4. **A backdated grant to a made-up thing Z, which removes H**: falls with the grant. If H had received that grant before R, Z is a member and has to be removed too.
5. **A backdated rotation of A with a box to itself**: unlisted, so invalid. Its secrets serve only for reading.
6. **Reusing counters of its own old sessions**: can void earlier writes of X's that R listed (issues/overlap-among-valid-commits.md).
7. **Withholding R** from others: they only learn it later.
8. **A removal of H made before H acts**: H's list leaves it out.
9. **A removal that lists nothing**: it takes away its own author's grant, so it is void.
10. **Using a key X had removed earlier**, or one it granted: the first is dropped by every node that held its removal first; the second is like 4.

Two members removing each other make a fork on A. Two leaving at once can leave A without an admin.

A copied key store is different from a lost node: the node can grant its node thing a new key and remove the old one, and keeps its grants. If the copy may hold the node thing's secrets too, remove it from A.

## What others see
A reader of a thing sees which node thing wrote each change, when each was granted and by whom. Where A holds a role, it also sees A's rotations. It sees nothing inside A, and nothing links a node's activity across accounts.

## Models
Each rule has a control: the model with the rule off fails. Searches: core/test/roles-model/README.md.

**Connection proofs** (`paths::proofs`; spec/sync-opens.md §2). A node proves its node thing and claims a path through A, with copies of grants the verifier may lack. The copies are judged for that proof alone.
- **The guard** (security, `-no-guard`): the proof counts for nothing if judging with its copies undoes a lowering the verifier's own reading applies. Without it a removed node undoes its own removal, by carrying its counter-removal of the remover, or a real removal of the remover whose own undoing it keeps quiet about. The price is that a true member is refused until ordinary sync brings the verifier the missing commits.
- **Sides are taken as on receipt** (`-no-receipt`): otherwise an honest member's copies can prove less than the same commits would once synced.
- **The role is the least along the path** (security, `-no-j`): otherwise a node holding only sync on A counts as a reader of everything A reads.
- A verifier that has not heard of a node's removal takes it for the account. The node then gets what a proven reader gets: Stranded messages, its reports trusted, being waited for. Opening a unit goes by secrets, so old keys gain it nothing here.
- In a permanent fork each verifier judges by its own side, and no copy switches it.

**Leaving** (`leave`; spec/keys.md §15). A leaves a thing T by a commit any of its nodes may make. One rule: a node of the leaver that may not rotate T judges T's keys as if the leave were not applied, until the leave is out. Each weaker rule fails:
- **Not rotating first where it may** (security): a node leaving T through A while it still writes T directly would go on under an epoch A's other nodes open.
- **Counting the leaver's own nodes as holding the leave** (data loss): two nodes of A see each other hold it, drop T, and no node that stays ever gets it.
- **Not waiting for the other leavers**: once a blind store has the leave the first node drops, and the second never learns of it.
- **Waiting with no peer to wait for**: a lone leave waits for ever.
- **Separate moments for keys and for dropping**: a node can be left with no epoch to open the unit by.
- **Applying the leave at once**: the node cannot log it.

Not modelled: whether a node losing T by someone else's commit can still open T's unit in the sync it learns that in.

## Not built
**Hidden mode**, for identities where nobody may see which node acted. One key, held by every node of the account, signs everything.
- A removal swaps the key: grant a new one, then remove the old one with the new. Two commits, since a key removing itself checks nothing.
- Costs: every removal puts every node's writes in question, an honest node's unsent work falls until vouched for, two honest swaps fork, and no writer sessions are possible.
- So nothing may assume that a thing is signed as by one node only.

**Hiding nodes behind a rotating signing identity** was built once and removed. A sealed inner signature told only the account's nodes who wrote. It cost about 130 bytes per commit, lists naming every commit of the account at each removal, and accounts that were not ordinary holders.

The reason both cost so much: under a shared key writes can be told apart only by time, so a removal has to vouch for everything. The unit of removal should be exactly what can be lost alone, one key store. A finer unit (a key per session) does not help, because a copied store holds them all.

A person whose nodes are all lost: issues/recovery-design.md. Settings: issues/settings.md.

## Costs
- A grant on A with its boxes at pairing, over 1 KB per role. A box per member at each rotation of A, so nest very large accounts.
- Each commit names A on its path, 16 bytes.
- Things minted with A as admin derive their epochs from A's, so a removal from A rotates none of them. One shared outside A pays a rotation of its own after each of A's (notes/representation.md).
- A's keys and its writers' evidence go into every unit it writes (issues/account-evidence-per-unit.md).

## Tests
- Engine and sync tests use `local_peer::make_account`, which must lay out commits as the library does (osis-account `harness_account_is_laid_out_as_the_librarys`).
- Engine `pairing::` covers 1, 2 and 5 of what a removed node can do, and `proofs::` the proofs. Backdated forks between nodes (3, 4, 8 to 10) have no engine test, only the model.
