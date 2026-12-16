# Readers learn rosters the promise keeps from them
> Summary: Breaks Who sees the roster (spec/permissions.md, Properties): a reader can learn who holds roles on other things, and a removed holder who joins later. The ways, why each exists, and the question for Tess on all privacy promises.
> Priority: normal
> Tags: tess-call, security, perm, crypto, sync, spec, keys-rethink

## Question for Tess
One question for this issue, issues/blind-store-learns-past-promise.md, issues/readers-see-readers.md, issues/per-thing-headers.md and issues/privacy.md. Today a thing's readers can learn who holds roles on other things. A node keeping data in a blind store learns which kept things carry which, every member's list of nodes, and what else a role commit wrote. For alpha:
1. hold both promises as written, each leak a bug, at a cost (headers per thing, more storage at stores, no cheap fix for a removed party seeing later role changes);
2. state weaker promises that name what leaks; or
3. hold the blind-store promise and weaken the roster one.

Then: a setting per thing that hides readers from each other, yes or no, and whether the two privacy defaults built the reversible way (issues/privacy.md) stay.

## Cause
What role data reaches a reader is decided by what a commit names and how it is wrapped, not by the reader's role. Each choice serves judging or delivery. No content and no key leaks.

## How it leaks
- **A writer shows its readers another roster** by stating a path through grants that give it nothing: evidence takes every write on a stated path's grants (issues/cert-epoch-walks-per-change.md).
- **A removed holder opens later grant writes** on its remover's path, as their certificate epoch is old (the same issue).
- **A departed party reads later role parts**, below.
- **Holders on a chain**: a reader whose chain to X runs through sync-only holders learns those holders, so it can follow the chain (notes/stubs.md).
- **Copies at an old epoch**: a role commit under an epoch that some needed reader cannot open also goes as a copy at an older one, which every holder of that epoch opens.
- **A copy holding more than its unit needs** stays readable there (issues/account-evidence-per-unit.md).
- **A sharing point that left**: once P ever held sync on X, P's peers go on being served X's role entries, so that the removal reaches those who are behind. Narrower: serve each entry only where P covered X just before it. A blind store cannot judge that.

A thing's readers knowing its own holders is allowed (hiding them: issues/readers-see-readers.md).

## A departed party reads later role parts
X is removed from S at epoch e. Y then grants Z. X can open the role parts of commits that give e (who was granted, the box keys), because they are wrapped under the epoch before e: a recipient may hold only that one. In practice it needs a peer that has not heard the rotation.

Both must be true of a fix: every recipient lacking e finds its box, and X does not learn who was boxed. Only a recipient's own key tells them apart.
- A sealed delivery per holder at each rotation: core delivers nothing to a holder outside the thing.
- Boxes outside, names under the new epoch: hides who was granted, not the box keys.
- The blob's key sealed per holder: shows X who was boxed, or costs trial decryption by every holder at each rotation.

Tess: a violation, not to be acted on before shipping unless a way without added complexity comes up.

Not checked since c0a69e6db2.
