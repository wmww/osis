# Sync: units kept in a blind store
> Summary: osis-sync's `unread` module: a blind store keeps a unit while a secret it holds fits the unit's head, what it does when none fits, the way back, and what it learns.

Spec: spec/sync-judgement.md §6, spec/sync-store.md §2 What a sync holder learns.

**Principle**: a node keeping a unit in a blind store holds its sync secrets, its role entries and its head, and nothing else of what it carries. It keeps the unit while a held sync secret derives a key of the head.

## The rule
- **Every held secret counts, not only the newest**: a box at an epoch the node made itself would otherwise hide the key of its grant.
- **Stranded**: when the head moves past every secret held, the store drops every entry and takes nothing. That is what a removal does to it, so no removal message is needed. A box arriving late costs a fetch.
- The head stays. It makes the stop stable, and is where the node tries its claim keys. It goes on showing its old secrets, or a node granted again after a further rotation would never move on.
- **The way back** is the ordinary rule for opens: a new grant carries a claim, whose secret opens the unit again.

## What such a node learns
- The thing's tid and role parts: its roster, every grant on it with its evidence, its mint admin, and when its keys rotate.
- The number, padded size, class, expiry and times of its blobs.
- That two units it keeps share a blob, and so how things nest, as far as that shows.
- Who connects: addresses, and the things they prove.
- Which entries were deposited, so that somebody without write acted.

It does not learn aspect keys, values, what the thing references, who wrote content, or how long history is kept. What it deleted it forgets. Where this falls short of the promise: issues/blind-store-learns-past-promise.md.

**What keeps that list short**: opens only for who proves a credential of the head; refusals that say only a code; dummy claims; random cursor keys per log; a fresh transport key per dial.
