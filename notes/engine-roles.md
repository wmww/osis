# Engine: role commits, keys and rotation
> Summary: How the engine reads and writes role-class data: grant writes, addenda, opened secrets and established epochs, the role flows and the rotation cascade. Rules: spec/permissions.md, spec/keys.md; why: notes/keys.md.

**Principle**: role-class data is held data like any other. Epochs are established only by held valid role commits. Everything a node owes because of roles (addenda, finalizes, rotations, re-seals) is derived from what it holds, never queued by arrival. Every path that encrypts runs the rotation cascade first.

## Grant writes
- A grant writes a new entry beside the reset of the holder's current one, never into a held entry: nested field writes combine two changes wrongly, so a raise could lose an `until`.
- A reset whose creation is not held names no holder. The commit waits and is read again when the creation comes.

## Addenda
Written unasked at each input's end (`flows/addenda.rs`; notes/addenda.md). Which commits a removal left out is one table, and whether this node should write is another, so entering the closure, a later grant of write or keys arriving each decide again with no trigger kept. What was received before a removal is fixed once the removal is held.

## Secrets and epochs
- **Ingestion**: a join reads only the box entries it touched. A thing whose secrets grew, by any route, has everything they may open read again, with the things down its record chains (`flows::reopen_from`). The result must equal a fresh load (`Engine::check_every_tx`).
- **Epoch state is a function of the held commits**, recomputed on read. Only opened secrets are stored, so no flip of a verdict can leave something behind. Derived epochs follow the mint admin's on read.
- A rotation commit is told by its write to `keys.0`. A re-seal copies history boxes, so counting those as a rotation was a modelled leak.
- An invalid commit's epochs never count. Its boxes open for reading only.
- **Reading-only secrets** (from commits still pending) cost a trial decryption per wrap, so they are capped per author and role.
- A may-grant grant's write to `secrets.0` may only add entries of its own, judged from the commit alone.

## Role flows
- A node signs as its node thing. Accounts, pairing and node removal are osis-account's (notes/accounts.md).
- A grant first makes the rotations it may, as sealing to a holder's keyset counts as encrypting under it. Then it boxes the current epochs of every role granted.
- **Departures** read no clock: a grant past its `until` departs only once finalized (notes/timed-ends.md).
- **Finalize**: a node about to encrypt under a thing first finalizes each grant there past its `until`.
- **The cascade** (`ensure_rotated`) is depth first: holders, then the thing. It returns the roles still blocked, and nothing encrypts under those.
- A rotation boxes the holders whose keys are held, and does not wait for the rest. A holder it overlooked opens its re-seal by its claim. Waiting would let one absent holder stall it.
- A re-seal runs at the end of a complete pass, after due rotations and finalizes.

## Own self-removals
The node's own departure blocks nothing while that commit has not gone out (spec/keys.md §15 Own self-removal). Counted, the removal would block its own logging. Other departures hold back what the node logs.
