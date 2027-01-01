# Forks
Forks are present by necessity only. They clutter both the abstract model and implementation, but the alternatives to them are worse.

## Motivation
osis things may have multiple admins at a time, admins may revoke themselves or other admins, there is no trusted coordinator, nothing technical can prevent a current or former admin backdating a commit and commits may be made while a node is entirely disconnected from the network, or only has connections (direct or indirect) to a subset of relevant nodes. These properties together (including some subsets of them) are impossible to implement without a significant compromise. Forks are that compromise.

## Why not blockchain
Even without multiple, equal admins, just the ability to transfer adminship of a thing reduces down to the same problem as preventing double-spend. Blockchains are the obvious solution, but they require connectivity to act, and can be made cheap, but not free. A blockchain solution may be considered in the future (likely optional), but for now for simplicity there's no blockchain integration.

TODO: this file us under maintenance. Forks will be specified in vision again in the future, but for now should be built sensibly based on other sources and best judgment.
