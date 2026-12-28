# Accounts
> Summary: Accounts as ordinary things: minting, contacts, pairing, revoking a node and what the revoked node can still do, what others see, the model of leaving, designs not built, costs.

**Principle: a node is an actor.** An account is an ordinary thing A. Each node acts as its own node root N, which holds a role on A. Pairing, revoking a node and a fork between nodes are an ordinary grant, revoke and fork on A. Core has no concept of an account: where the ordinary rules fall short, they are fixed for every actor.

## The arrangement
`osis-account` (libs/account) makes it with the `osis` API alone.
- **Minting**: the node mints A with N as mint admin, references it from N's `holds.0`, and names it in N's `settings^.0`. In the same write it mints A's **profile**, with A as admin. A needs no key actor of its own: one would be held by nobody, or shared.
- **Roles**: a node that may pair and revoke others holds admin on A. One that may not holds write.
- **Home is A itself**, so what the person makes is minted with admin A and held from A's `holds.0`. A separate home would buy only sharing home without the account, which a realm gives.
- **The node root** holds the node's strong references, and nobody holds a role on it. What the account needs to know about a node is therefore an entry on A, keyed by N: `dial.0`, `caps^.0`. Giving A write on N instead would make the two read each other (notes/keys.md, Sealing to actors).
- **Two accounts on one node** that should not be linked need a node root and a key each.
- **Dialing**: a node dials what the `dial.0` of the things it reads lists: its account's nodes by A's, contacts by the profile's.
- **Undo is per node**, as it acts on the author's commits. Across the account it would need the person's writes to name the account, and is not built.

## Contacts
A contact is made by a link (a grant needs the grantee's public keys, spec/permissions.md §2.4). `Realm::contact_link` gives read on the profile, for one use by default. `Realm::add_contact` redeems it for the other account. One redemption makes each side known to the other, so each can grant the other roles, but each side reads the other's profile only after redeeming a link to it.
- A profile names its realm in `realm:of.0`, which any writer of the profile can set. So it is believed only where that realm is a direct admin of the profile.
- An unredeemed link lets whoever holds it read the profile until it is ended.
- Dropping a contact also leaves the link's thing, so no stale role stays behind.

## Pairing
Two texts, carried by whatever means the users have (a QR code, the clipboard).
1. The **offer** holds a single-use link to an empty thing minted for it, A's locator and a one-time secret.
2. The **request** names the new node, tagged with the secret.
3. The new node joins the offer's link. Only then does the offering node grant it admin on A. So a node that never comes is granted nothing, and nothing of A reaches a node before its grant.

Whoever holds an offer can pair a node of their own with it. It is good once, while the `Offering` is kept.

A node paired after a backdated fork takes the side the dates give, under which its pairer may have no role. A node coming back after its revoke is paired as a new thing with a new key: granting the old one again would bring back every write its key made after the revoke.

## Revoking a node
`Account::revoke_node` is one role commit R: the revoke with its list, and A's rotation. It says erase unless the user says otherwise, and drops the node's entries on A and the profile. It returns the account's links that still work, since the revoked node keeps their seeds. The rule is any actor's (notes/revoking.md). For an account it means:
- **The revoker's own standing is safe**: its list leaves out every role write of the revoked node with which the revoke would not apply.
- **On a thing the revoker does not hold**, its list names nothing. There what the revoked node did stands only by the vouches of others (notes/vouches.md).
- **A write nobody had received** cannot be told from a backdated one. It is discarded, and the app is told. A node still in its owner's hands should be synced first; a lost one is revoked at once.
- **Other things learn of R** by A's log, which any node holding the thing and A brings.

### What the revoked node X can still do
It has its key and every thing's key it held.
1. **Writes honestly stamped after R** count until R arrives, and a writer that compacts meanwhile keeps them for good (issues/snapshot-keeps-late-revoked-write.md). **Backdated ones** are on no list. A lying witness can make them count, within what it could write itself.
2. **A backdated revoke of its revoker**: nodes that held R first keep it. One that was offline may hear X first and side with X until its user switches. X reads what that node encrypts meanwhile.
3. **A backdated grant to a made-up thing Z**, which revokes the revoker, falls with the grant. If the revoker had received that grant before R, Z has to be revoked too.
4. **Reusing counters of its own old sessions** can void earlier writes that R listed (issues/overlap-among-valid-commits.md).
5. **Withholding R** from others only makes them learn it later. A revoke that lists nothing takes away its own author's grant, so it is void.

Two nodes revoking each other make a fork on A. Two leaving at once can leave A without an admin.

A copied key store is different from a lost node: grant the node root a new key actor and revoke the old one, and it keeps its grants. If the copy may have read what the node reads, revoke the node from A too.

## What others see
A reader of a thing sees which node root wrote each change, when each was granted and by whom. Where A has or had a role, it also sees A's permissions unit: every node A has or had, with which role and since when. So does whoever knows A's tid. Nothing links a node's activity across accounts.

## The model of leaving
(spec/keys.md §12; `git show db9ebab027:core/test/roles-model/src/leave.rs`.) A leaves a thing T by a commit any of its nodes may make. One rule: a node of the leaver that may not rotate T judges T's keys as if the leave were not applied, until the leave is out. Each weaker rule fails:
- **Not rotating first where it may** (security): a node leaving T through A while it still writes T directly would go on under a key A's other nodes open.
- **Counting the leaver's own nodes as holding the leave** (data loss): two nodes of A see each other hold it, drop T, and no node that stays ever gets it.
- **Not waiting for the other leavers**: once a blind store has the leave the first node drops, and the second never learns of it.
- **Applying the leave at once**, or separate moments for keys and for dropping: a node can give the leave to nobody.

## Not built
**Hidden mode**, for identities where nobody may see which node acted: one key, held by every node of the account, signs everything. Writes can then be told apart only by time, so every revoke puts every node's writes in question, two honest key swaps fork, and no writer sessions are possible. The unit of revoke should be exactly what can be lost alone, one key store. A rotating signing identity was built once and removed for the same reason. So nothing may assume that a thing is signed as by one node only.

A person whose nodes are all lost: issues/recovery-design.md. Settings: issues/settings.md.

## Costs
- A grant on A with its seal at pairing, over 1 KB. A seal per node at each rotation of A, so nest very large accounts.
- Things minted with A as admin derive their keys from A's, so a revoke from A rotates none of them. One shared outside A pays a rotation of its own after each of A's.
- A's log is held once by every node holding a thing A has a role on.
