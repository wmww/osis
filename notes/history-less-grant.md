# Grants without history
> Summary: A grant that hands over no earlier history (`GrantOpts::reads`, `grant --reads`): what a newcomer gets, why floors and snapshots, what was rejected. Through an actor it does not hold: issues/history-less-grant.md.

Rules: spec/keys.md §8, §11.

## What a newcomer gets
- **The current state, never a commit from before**: no earlier version and no past signal. A document shows its finished text; a chat no past message but its settings and name. Hiding existing content while showing new additions is not offered.
- Two choices per grant: from now, or all history. A default per thing is a setting. Showing history later is a later grant with history.
- **Revoked and added again**: it keeps what it read before, and never gets what was written between.
- Content written beside the grant by a writer that had not heard of it reaches the newcomer once a writer holding that content syncs. Two such grants at once each read what was written around the other.
- A hostile actor granted without history gets nothing from before its grant by making keys of its own, or through anyone it grants.
- A snapshot carries merge metadata no read shows (authors and stamps of live writes, anchors). Rejected: a snapshot form without them, which would change the merge rules to hide metadata alone.

## Why floors
A floor is a number on a key: the first key an actor without history may have. A key is carried by no key of a higher floor and sealed to no actor with a higher one.
- **The grant makes a new key**, or the newcomer would open what was written under the old one.
- **A floor leaves a tip behind**: those with history need the keys the new one may not carry, each sealed to them.
- **An actor hands on no more than it has**: its grants carry at least its own floor. Else an actor without history adds a node of its own with history.
- **Read against the keys there are**: a floor above every key would leave nothing due for ever, and one written by a hostile hand counts as no more than the newest key.
- **Changing a grant keeps its floor** unless its writer shows history, or renewing a grant would hand it the past.
- **Roles secrets**: the newcomer must hold the role commits others judge by, so it gets a secret that opens those of before and no content.

## Why snapshots
- Commits from before stay out but for purge requests, which must reach whoever was given what they purge (spec/keys.md §10), and snapshots bring the state: one mechanism for "a node that never held these bodies reads as this one", shared with purge. Rejected: no snapshot of anything from before the grant (such an aspect would never compact again); one snapshot for many aspects.
- **Writes that expire** get a snapshot each, ending when they do, so the newcomer reads at every time what a reader with history reads. Rejected: rounding expiries together, as values would end early or late.
- **An edit of a message from before shows nowhere.** Rejected: "an edit whose original is not held", as a chat's edit purges the original by default.
- **The setting is written again** under the new key, as the newcomer opens no earlier one.
