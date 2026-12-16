# Forks
Forks are present by necessity only. They clutter both the abstract model and implementation, but the alternatives to them are worse.

## Motivation
osis things may have multiple admins at a time, admins may revoke themselves or other admins, there is no trusted coordinator, nothing technical can prevent a current or former admin backdating a commit and commits may be made while a node is entirely disconnected from the network, or only has connections (direct or indirect) to a subset of relevant nodes. These properties, put together, are unfortunately impossible to implement. osis does not care. osis implements them anyway.

## Why not blockchain
Even without multiple, equal admins, just the ability to transfer adminship of a thing reduces down to the same problem as preventing double-spend. Blockchains are the obvious solution, but they require internet and can be made cheap, but not free. A blockchain solution may be considered in the future (likely optional), but for now for simplicity there's no blockchain integration.

## The fork concept
When two commits conflict such that there is no unambiguously correct decision, we consider this a fork. At a given time each node that reads a forked thing is either on a side of the fork, or has the thing in a pending state. When a thing is in a pending state, reads and writes to it fail (at the API boundary, this behaves similarly to if the thing is not synced).

## Forks on blind stores
A node that does not read a thing (syncs it in a blind store) syncs all sides of a fork and does not choose a side/pending state.

## Automatic side selection
Sometimes a fork exists but a node uses information available to it (for example if the node is admin on one side but not the other, if it saw one of the conflicting commits earlier than the other, etc) to select a default side. When a default side is selected info about the fork and the ability to switch side is still available via the API, but the app/tooling may choose to not surface the alert to a user.

## User interaction
In the case of an unresolved fork with no clear default side, osis puts the thing into the pending state and attempts to surface the situation to a user. There is no assumption that the app/tooling/etc interacting with osis has a means to do this, or even there is a user to surface to. If not, the forked thing just doesn't work until the fork is resolved, or perhaps never. The API provides a way to receive fork notifications (possibly with the same mechanism as other errors/alerts), and a way to select a side of a particular fork.

## Network-wide resolution
When one of the offending actors has been revoked on all sides of the fork (for example by themselves or an undisputed admin) the fork is considered resolved and the thing starts working as normal with no user decision. This syncs to all available nodes, and may flip a prior default or explicit side decision.

## Indirect effects
Actor things can fork as well as non-actor things. While a node holds a thing actor in a pending state, all things it has roles on are no longer accessible through it. Once the fork is resolved or a side is selected they become accessible again as normal.

## Harm scope
Put together, this means a recently revoked admin can temporarily brick a thing (and all things accessible through it, in the case of an actor) pending user interaction. Even a long-revoked admin can do this for newly connected nodes. Cases involving nodes being offline/only connected to a subset of relevant nodes for long periods may result in worse fork behavior than normal. Forks may happen even when all nodes are acting in good faith, but in this case either of the actors causing the fork may resolve it across the network in the other's favor. Forks are only caused in some situations involving revoking/lowering an admin. All fork problems can be resolved by manual user intervention on all affected nodes.
