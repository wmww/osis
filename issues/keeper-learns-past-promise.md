# What a node keeping data unread learns: broken at the root
> Summary: Broken at the root: spec/sync.md §2 (a node keeping T unread learns of T's readable closure nothing but entry counts, sizes and timing: no tid, structure or roles beyond T's role entries and its record chain's) and spec/sync-store.md §2 (What a sync holder learns). Carriage, stubs, opens, addresses and headers each show such a node more: which units share blobs, its stubs' addresses, its account's whole roster chain, the things a role commit also writes. Each is filed alone while the promise stays as written. The umbrella of the faces below.
> Priority: normal
> Tags: tess-call, security, sync, spec

## Root cause (as far as known)
What a keeper sees is decided by how delivery works (one ciphertext per blob across units, stubs named and followed so readers find chains, addresses computed from tids, a signed header naming every thing written), never checked against the promise. No model checks what a keeper learns (held-model `addresses` has no privacy; NetOpen none).

## Faces
- **Units linked at rest**: one blob wrapped under each carrying unit shows a keeper of T's and D's kept units D's entries as a subset of T's (issues/sync-units-linked-at-rest.md).
- **Stub names in every open**: a peer learns the addresses of the node's stubs (teams, contacts, linked docs) and, by the class answered, that it reads them (issues/stub-names-in-every-open.md).
- **Holder stubs follow upward**: a store keeping a team doc unread follows every member account's roster, keysets and rotation timing (issues/holder-stubs-follow-upward.md).
- **Addresses are guessable**: anyone holding a tid computes its unit's address, confirming stub statements and Wants (issues/addresses-guessable.md).
- **Headers of role commits**: a sync holder opens each role commit's header, naming every thing and aspect it writes (issues/sync-holder-sees.md; issues/per-thing-headers.md would close it).
- **The filter shown**: a node keeping S unread shows its filter to every connection, so anyone holding S's public values learns it keeps S (issues/sync-tess-calls.md, built the reversible way).

## Not a problem
- A keeper knowing whom it works for (by account) and that units share a writer (spec/sync-store.md §2 allows it).
- What readers learn of rosters: issues/roster-shown-past-promise.md, another promise.

## What deciding needs
- Tess: hold the promise as written, or state what a keeper learns (and whether a privacy pass on keepers, what one needs to bill and refuse abuse, comes before shipping). Each face is then a bug, or a case the weaker promise names.
- If held: a model of what a keeper observes, then per face the change the issue names (a fresh encryption per kept unit, stubs named only where covered, keyed addresses, per-thing headers).
