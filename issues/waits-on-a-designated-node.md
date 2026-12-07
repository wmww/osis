# Holders wait with no bound for one particular node
> Summary: Broken at the root: No designated node (notes/principles.md, Shape of the design): several things wait, with no bound, for a node holding one particular power to act or connect: a left-out holder for a writer that reads it, a stopped store for a re-grant it cannot learn, readers of a junk-deposited section for a writer that opens it. That node may be gone for good. Users see a member or device locked out of data it may read until someone else's device happens to act. The umbrella of the faces below.
> Priority: normal
> Tags: tess-call, sync, keys, perm, spec

The principle: no design waits for a particular node to do something; any node may be gone for good, and a stall with no bound is a bug however rare. If it is fine for nobody to do X, nobody needs the power to do X.

## Root cause (as far as known)
Some acts only a node with a particular power can take: re-sealing a left-out holder (a node that may rotate and knows the holder's keyset), promoting a genuine deposit (a writer opening its section), clearing deposits (a writer). The design counts on such a node eventually acting, or meeting the waiter; the waiter has no route to ask anyone else, and no other holder may act for it.

## Faces
- **A left-out holder** waits for a writer of the thing and one of its nodes to connect (issues/left-out-holder-waits-for-a-writer.md).
- **A purge at another bag's stores** waits for a writer of that bag (issues/purge-not-prompt-at-carrying-bags.md).
- **Readers of a junk-deposited section** wait for a writer that opens it (rule: spec/sync-deposits.md Junk sections, "until a writer of S that opens the section is online").
- **A filled deposit budget** waits for a writer (rule: spec/sync-deposits.md Deposit budget, "while no writer is online").
- **A holder granted without history** reads a write made beside its grant only once a writer holding it completes a pass, never while every such writer stays away, though a reader holding it is online (rule: spec/keys.md §17 Granted without history).
- **An ended link** is followed for good while every source refuses its claim: a wait that never ends rather than one on a role (issues/ended-holder-untold.md, A link every source refuses).

## Not a problem
- A wait that ends once any node holding the data syncs with the waiter: availability, which the threat model leaves to holders.
- Nothing to wait for: data gone at every node alike.
- A hostile admin withholding (inside the threat model).

## What deciding needs
- For each face: whether any holder that sees the wait may end it (the power widened, or a route from any holder), or Tess accepts a weaker principle naming the wait.
- A liveness property in the models to check the answer against: TLA rotation Depth0 already finds the left-out case (`D0_gone_live2`); held-model and the sync models check none.
