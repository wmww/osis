# Accounts
> Summary: Accounts as ordinary things: the account, its actor and the home, minting, contacts, pairing, servers, revoking a node and what the revoked node can still do, what others see, the model of leaving, designs not built, costs.

**Principle: a person is an actor.** An account is an ordinary thing A whose grants are the person's nodes. A's actor F is the person, to everybody. Pairing and revoking a node are an ordinary grant and revoke on A. Core has no concept of an account: where the ordinary rules fall short, they are fixed for every actor.

## The arrangement
`osis-account` (libs/account) makes it with the `osis` API alone. An account is two things and the actor of the first (`Account::{thing, actor, home}`):
- **A**, whose grants are its nodes, with their caps and dial entries and the seeds of F's keys. A node that may pair and revoke others has admin on it, one that may not write. Only the nodes see it.
- **F**, A's actor: whom others grant, and as whom every node writes what the person makes. "Me".
- **A home H**, minted with F and held from A: what the person makes is minted with F and held from H, with their profile, contacts, links and common settings.
- **Why a home**: a commit is by one actor. A is written as a node, what the person makes as F, so holding it from A would take two commits, and a server that keeps H would see the nodes.
- **Minting** takes several commits: H is held from the node root until A holds it, so one cut short loses nothing, and `Account::make` called again finishes it.
- **The node root** N holds A, and its `settings^.0` names it.
- **A realm** is the same (`Realm`), its members granted on its thing by their own actors. An account is the realm of a person's nodes.
- **Dialing**: a node dials what the `dial.0` of the things it reads lists: its account's nodes by A's, contacts by the profile's.

## Contacts
A contact is made by a link to the profile (a grant needs the other's keys, spec/permissions.md §2.4), for one use by default. `Realm::add_contact` redeems it for the other home. Each side then knows the other's actor and can grant it roles, but each reads the other's profile only after redeeming a link to it.
- A profile names its person in `realm:of.0`, which any writer of it can set. So it is believed only where that actor is an admin of the profile.
- An unredeemed link lets whoever holds it read the profile until it is ended.
- Whoever reads a profile sees its other readers, as actors.

## Pairing
Two texts, carried by whatever means the users have (a QR code, the clipboard).
1. The **offer** holds a single-use link to an empty thing minted for it, A's locator and a one-time secret.
2. The **request** names the new node, tagged with the secret.
3. The new node joins the offer's link. Only then does the offering node grant it admin on A. So a node that never comes is granted nothing, and nothing of A reaches a node before its grant.
4. The grant seals F's keys to it. It then acts as the person everywhere at once, with no other thing written and nobody else online.

Whoever holds an offer can pair a node of their own with it. It is good once, while the `Offering` is kept. A node coming back after its revoke is paired as a new node: granting the old one again would bring back every write its key made on A after the revoke.

## A server
A node that keeps a person's things in a blind store gets sync on **the home and on each thing to keep, never on the account**: whoever keeps A sees its grants, the nodes. On the home it sees F alone. The one granted is the node's actor, whom the address it gives out names: so it is found by that alone, and needs to write nothing. To grant it, it must be known: a link of its to some thing is redeemed first (notes/dogfood.md).

## Revoking a node
`Account::revoke_node` revokes it on A and replaces F's keys, and then those of every realm and client F leads to, at once. It needs nobody else online. It says erase unless the user says otherwise. It clears the dial entries on A and the profile, as none says whose it is: each node left puts its own back. It returns the account's links that still work, since the revoked node keeps their seeds. The rule is any actor's (spec/actors.md §8). For an account it means:
- **What the node had written as the person** stays where it came in time. A node that had it speaks for it to those who hear of the revoke first.
- **A write nobody had received** cannot be told from one made up after. It is discarded, and the app is told. A node still in its owner's hands should be synced first; a lost one is revoked at once.
- **On A itself** the ordinary rules of a revoke hold, with the revoker's list (notes/revoking.md).

### What the revoked node X can still do
1. Read what it held, and what comes under the keys it has until each thing's next key.
2. **Write as F** to those who have not heard, until they do. Whoever hears takes nothing more by its keys.
3. **Leave a fork of F's keys**, by a succession of its own from the keys it had. Those behind F go by who is still in, others by what came first; the next succession of those left ends it.
4. **On A, a backdated revoke of its revoker**: nodes that held the revoke of X first keep it. One that was offline may hear X first and side with X until its user switches.
5. **Withhold the revoke** from others, who then learn it later.

Two nodes revoking each other make a fork on A. Two leaving at once can leave A without an admin.

## What others see
A reader of a thing sees F, never N, A or how many nodes there are: not in what it is sent nor in what it stores (libs/account/tests/it/stories.rs searches both). It sees that F's keys changed, and when. H's tid may show, as that of any thing a commit writes. The network address can tie two identities of one node together. The person's own nodes see which of them wrote what (`Stamp::behind`).

## The model of leaving
(spec/keys.md §12; `git show db9ebab027:core/test/roles-model/src/leave.rs`.) A leaves a thing T by a commit any of its nodes may make. One rule: a node of the leaver that may not rotate T judges T's keys as if the leave were not applied, until the leave is out. Each weaker rule fails:
- **Not rotating first where it may** (security): a node leaving T through A while it still writes T directly would go on under a key A's other nodes open.
- **Counting the leaver's own nodes as holding the leave** (data loss): two nodes of A see each other hold it, drop T, and no node that stays ever gets it.
- **Not waiting for the other leavers**: once a blind store has the leave the first node drops, and the second never learns of it.
- **Applying the leave at once**, or separate moments for keys and for dropping: a node can give the leave to nobody.

## Not built
A person whose nodes are all lost: issues/recovery-design.md. Settings: issues/settings.md. One node acting for several accounts as the app's own notion: a node's settings name one, though it may act for any whose thing it holds.

## Costs
- A grant on A with its seals at pairing, over 1 KB, and a seal per node at each replacing of F's keys: nest very large accounts.
- A write as F carries a second signature, for who is behind it: about 3 KB more.
- Things minted with F derive their keys from F's, so a revoke rotates none of them by itself. One shared outside pays a rotation of its own after each.
