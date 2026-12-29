# Permissions: concepts and patterns
> Summary: The permission concepts (actors, roles, equal admins, `sync`, mint admins), may-grant, sharing, moving a thing, usage patterns, public content, anonymous writing, the last admin, a revoked reader's copy. Map of the other permission notes.

Principle: **a small set of concepts that compose**: things, actors, four ordered roles. A thing has grants, an actor has keys. A changing set of people is managed in one place by giving a thing an actor; nesting (a company, its departments, their people) follows and is not built in. Roles live on grants, never on references.

Other permission notes: actors, their keys and who is behind them: notes/actors.md; revoke and lists: notes/revoking.md; vouches: notes/vouches.md; links: notes/links.md; who may purge: notes/deletion.md; how perm judges: notes/perm.md; keys: notes/keys.md; forks: notes/forks.md; grants without history: notes/history-less-grant.md.

## Concepts
- Any thing may be shared with any actors: people, agents, organizations, a single note. Identity is the tid, so keys change freely.
- **A grant names an actor**, and nobody is granted anything on one. Who may act as a thing's actor, and at which level, is the role they have on that thing.
- **Core has no concept of an account, a profile or a home**: a library makes them of things and actors (notes/accounts.md).
- **A node acts by keys that change**: when who is behind an actor changes, its keys are replaced, and its grants stay. A key written on paper of an actor granted admin can read and take over what that one was granted, and is one admin among the others (issues/recovery-design.md).
- **Everyone with a role sees the grants, blind stores included**, in the clear. They name actors, and nothing of who is behind these.
- Admins are equals: seniority ranking is unintuitive and leaks into UX (notes/rank-design.md). A hostile admin is out of scope beyond per-node sides in a fork (notes/forks.md).
- Not promised: anonymity against network, timing and style analysis; a revoke reaching anyone before one of the revoker's nodes next syncs.
- **Role `sync`** has no secret, so taking it away changes no key: peers stop serving once they hear.

## May-grant
A grant's value is a role and a may-grant flag. Without the flag, link joiners are either unnamed or able to evict each other.
- **Behind an actor** an admin's grant is for its admins to use, and may-grant for its writers. Reading behind it grants nothing, as the least role on the way counts (vision). So a commit is never signed with a key for read, which only opens and proves who asks.
- With it an actor adds others up to its own role. It takes nothing, carries no list, and only adds an actor with no current grant there.
- **A lower level is an arrangement**: to let a person add readers and no more, a thing A holds read with the flag by its actor, and the person has write on A.
- Clearing the flag asks after the grants made by it, as a lowering does.
- Vision has three levels (issues/deputize.md).

## Mint admins
**The mint admin is fixed by the record's hash and is an ordinary admin** (spec/permissions.md §1.3, spec/wire.md §3).
- **Why in the record.** Whatever lets a node write the first grant without being an admin could be used again later, dated back. Fixed by the hash, there is nothing to repeat. The grant stands from the start, is stored nowhere, and goes like any other. So a million things minted with one admin cost nothing to judge.
- **Why nobody above the admins.** An authority that cannot be revoked is a hidden admin its users cannot change. The price is forks.
- **Minting needs no permission**: whoever may write as F may mint a thing with admin F.
- **Revoking the record's grant** has no entry to reset, so the revoke writes a marker for it. From then the thing's key is its own (spec/keys.md §2).
- **What a thing was minted with is history, not a role**: no API call reads it. It says whose key a derived one comes from.
- **A thing's `created.0` goes where its other parts go**, and the mint admin's readers reach the thing only by a reference. Rejected: carrying it under the mint admin's unit too, which means keeping the record of everything ever minted with an account.

## Sharing
- One note: a grant on N, a seal of N's key to the grantee. A set: a thing strongly referencing each, whose actor is granted read on each. A set meant to be shared as a unit is better minted with one common admin. A grant does not extend to what its thing references.
- Rejected: a separate thing per thing to hold its roles (doubles thing count); a thing listing shared tids (a verifier could only check writes after syncing the set).

## Moving a thing
- **Grant then revoke**: grant the new party admin, revoke the old one. The tid stays; a large set moves by handing over one shared thing.
- **Plain copy**: mint M with the new party as admin and write T's current values as one's own writes. Loses authorship, edit history and what others may purge.
- **Rejected: a copy with imported history.** Re-sourcing another thing's writes onto M interacts with purge, retention, validity and arrival order everywhere, while nothing first-party moves. The earlier design: `git log -S 'Import commit' -- spec/permissions.md`.

## Patterns
- **Grant on a thing**: ad-hoc share of one or a few things. A seal of over 1 KB per actor, and a rotation after any of these replaces its keys, so not per note in a folder.
- **Shared mint admin** (spreadsheet): one actor is the mint admin of everything, all writers edit everything, revoke by the list rule.
- **Root thing**: a minimal thing whose admins are a few accounts; an organization's shared spaces, chats and docs are minted with its actor as admin. Root admins can revoke anyone below; a shared space can shed the account that minted it.
- **Shared tag, realm**: notes/tags.md. **Chat**: notes/chat.md.
- **Participation needs write**: a blind store takes content only with a writer's stamp, so a shared space's participants are writers of the space's thing; a writer removing a strong releases what only it held (spec/sync-set.md §3).

## Public content
The public is an actor as any (notes/actors.md, The public). What granting it a role means, for whoever makes an app:
- **Sync or read**: everybody reads, and nobody can do anything to the thing. A revoke ends it for what is written from then on.
- **Write**: everybody writes, unnamed, and whoever comes by may change or purge what was written so, and delete at blind stores. A revoke keeps what an honest node had by then.
- **May-grant**: everybody lets in whom they like. Each of these stays until revoked by itself.
- **Admin, or minted with it**: for good. Everybody can do everything, and once an admin revokes it, anybody may still fork the thing for whoever comes new. The remedy is a new thing.
- **On a thing with an actor**, everybody acts as that actor, up to the role.

A pattern; needs no core mechanism. A public site off live osis data needs something holding the key to render: a rendering gateway, a node reading the thing as the public and serving HTML (the default); or a link plus a static JS reader, invisible to search engines. Which actor wrote it is public and stays so: a dedicated publisher identity that writes snapshots hides it. Deletion is best effort.

## Anonymous writing
Not a priority; needs no machinery. Network, timing and style leaks apply to all.
- Pseudonym: a fresh actor with its own key, joined via a link or grant.
- Known writers, unlinkable edits: several people share one actor that has write on the thing. Any of them can purge any of its edits, and its edits made offline die at its revoke.
- Re-publisher: a node the writers trust signs their edits again under its own identity.

## The last admin
Principle: **a thing goes adminless only by a call that says so.** The rule is the API's (notes/api.md, The last admin): a local confirmation, nothing on the wire. Built as `apply::validity::leaves_no_admin`, called from the writer rules of every local role commit. An actor that ends goes past it (issues/close-leaves-adminless.md).
- **No reader judges it**: two concurrent leaves leave a thing adminless, as a deliberate leave would; two admins revoking each other leave one.
- An adminless thing: its actors read and write as granted, nobody grants (but by may-grant grants) or writes admin-only aspects, nobody destroys it; only its record's `expires` ends it. Nothing recovers it.

## Admin-only aspects
The `^` marker in the AK (spec/data-model.md §2): a delta of one needs admin, judged from the AK alone, with no schema (engine `write::required_role`). A lowering's list covers `^` aspects with the role parts, else an admin lowered to write would lose every `^` write.

## Role history
- **A role commit writes one thing.** Changing roles on several things is several commits made in one transaction, so a thing's readers and blind stores never see in its grants what else was changed.
- **No role aspect is snapshotted**: every role commit is held whole, and a node that starts holding a thing judges all of them. A chat of a thousand people after a few thousand joins and leaves has about 10^4 role writes of some 370 B.
- **Rejected: grants snapshots.** A write anywhere below may rest on any grant of write ever made and its list, so those must stay for good: it saves 1.1 to 2.6 times for writers' grants, and a much-used grants' snapshot does not fit a blob.

## A revoked reader's copy
**The write that ends a role says whether the copy stays** (spec/keys.md §13). Only its writer reads the thing's default, `retain` in `retention^.0` (absent: erase). Reading the default at the ending was rejected: a default changed later changed endings judged later, and nodes disagreed.
- It is a bit in the commit's header beside the actor it ends. A liar gains nothing: whoever signs an end chooses retain anyway, and a copy keeps only what its node already opened.
- **Revoking a node erases**, whatever the account's default.
- **A copy stays while one way to it keeps**, judged with every actor lost beside it, so the order they are acted on in does not matter.
- Rare corners: a purge after the revoke usually never reaches the copy; a hostile source, or part of the history missing, can make a copy be erased, never one be kept.
