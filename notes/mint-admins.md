# Mint admins and record chains
> Summary: Why every thing's creation record names a mint admin, why that one is an ordinary admin that can be removed, and what a record chain is for.

Rules: spec/permissions.md §1.3, spec/wire.md §3.

**Principle: the mint admin is fixed by the record's hash and is an ordinary admin.** Nothing about creating a thing can be used again to grant on it, and nothing outranks its admins.

- **Why in the record.** Whatever lets a node write the first grant without being an admin could be used again later: the record is public to every reader, and its creator could always sign another "first grant", dated back. Fixed by the hash, there is nothing to repeat. The grant stands from the start, is stored nowhere, and goes like any other.
- **Why nobody above the admins.** An authority that cannot be removed is a hidden admin its users cannot change. The price is forks (notes/forks.md).
- **One class of admin.** An admin of a thing's mint admin is an admin of the thing, through the record's grant like through any. If it granted itself a role on the thing too, it keeps that when it loses the first, until somebody removes it.
- **Minting needs no permission**: any writer of G may mint a thing with admin G, if G is an actor.
- **Removing the record's grant** has no entry to reset, so the removal writes a marker for it. An admin of the mint admin leaves by a self-removal; an admin of the thing removes the mint admin as it would anyone. From then the thing's key is its own (spec/keys.md §2).
- **The record chain** says which things' roles flow down and whose key a derived one comes from. No API call reads it: what a thing was minted with is history, not a role.

## Where a creation goes
A thing's `created.0` goes where its other parts go, and the mint admin's readers reach the thing only by a reference. Rejected: carrying it under the mint admin's unit too. A node that let the thing go and one that holds it then disagree for good about what that unit needs, and settling it means keeping the record of everything ever minted with an account.

## Costs
Record grants are never stored, so a million things minted with one admin cost nothing to judge beyond the role commits. Moving a thing to another organization is a grant and a removal (notes/permissions.md, Moving a thing).

In osis-perm a record's grant is read from the record where no write changed it. A record arriving late sets its grant from the start and takes again only the commits that waited for it.
