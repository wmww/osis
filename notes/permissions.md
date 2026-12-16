# Permissions: concepts and patterns
> Summary: The permission concepts (actors, roles, equal admins, nodes, `sync`), sharing, usage patterns, the last admin, public content, anonymous writing. Map of the other permission notes.

Principle: **a small set of concepts that compose**: things, actors, three kinds of them, four ordered roles. A changing set of people is managed in one place by making it an actor; nesting (a company, its teams, their members) follows and is not built in. Roles live on grants, never on references.

Other permission notes: removal and lists: notes/removal.md; what a write states and how it is judged: notes/write-path.md, notes/path-form.md; addenda: notes/addenda.md; mint admins: notes/mint-admins.md; links: notes/links.md; a removed reader's copy: notes/retained-copy.md; who may purge: notes/deletion.md; timed ends: notes/timed-ends.md; the walk: notes/perm-paths.md; keys: notes/keys.md; forks: notes/forks.md.

## Concepts
- **An actor is whoever may hold a role** (spec/permissions.md §1.1). A strong reference says a thing belongs to a closure and grants nothing (notes/node-closure.md, Design rules).
- Any thing may be shared with any actors: people, agents, organizations, a single note. Identity is the tid, so keys change freely.
- A role on an actor covers both editing it and acting as it: only its role data would differ, and that is for admins anyway.
- **A key actor is an actor, not a thing**: it signs, may be granted roles and boxed keys, and never changes. To change a node's key, grant a new one and remove the old. A key written on paper and granted admin can read and take over what it was granted, and is one admin among the others (issues/recovery-design.md).
- **Everyone with a role sees the roster, blind stores included**, in the clear. What protects it is that an honest node serves it only to whom the roster names. Hiding readers from each other: issues/readers-see-readers.md.
- Admins are equals: seniority ranking is unintuitive and leaks into UX. A hostile admin is out of scope beyond per-node sides in a fork (notes/forks.md).
- Not promised: anonymity against network, timing and style analysis; a removal reaching anyone before one of the remover's nodes next syncs.
- A commit spanning two things reveals to a reader of only one no values, only metadata (spec/crypto.md, Readers); the exact metadata is spec/wire.md §4's.
- A node signs as its node thing, minted with its key (spec/sync-set.md §1 Node thing); readers dial nodes by their entries in `dial.0` lists (spec/sync-set.md §1, notes/networking.md). A thing of nodes readable by contacts is rejected: it leaks the node roster.
- **Role `sync`**, below read: holding and serving the thing with no key to it. Roles are a total order, so grants, may-grant and removals are the same rules over one more level. It has no secret, so taking it away changes no key: peers stop serving once they hear.

## Sharing
- Sharing never changes a tid or mint admin, and nothing moves a thing (Moving a thing, below).
- One note: a grant on N, a box of N's key to the grantee. A set: a thing that is an actor, strongly referencing each thing and granted read on each (one grant per thing, one commit). A set meant to be shared as a unit is better minted with one common admin.
- A strong grants no roles: a grant does not extend to what its thing references.
- Rejected: a separate thing per thing to hold its roles, at creation (doubles thing count); a grant-set thing listing shared tids (a verifier could only check N's writes after syncing the set); per-thing derived content keys plus an encrypted hint per blob (loses crypto-shredding and add-a-wrap sharing).

## Moving a thing
- **Grant then remove**: grant the new party admin, remove the old one. The tid stays; a large set moves by handing over one shared thing (notes/principles.md, Core permits).
- **Plain copy** (needs nothing in the protocol): the mover mints M with the new party as admin and writes T's current values as its own writes; T stays. Loses original authorship, edit history and others' purge rights over the copied values.
- **Rejected: a copy with imported history.** An import commit re-sourcing another thing's writes onto M (with `was.0`/`moved.0` links resolving references at read time) interacts with purge, retention, validity and arrival order everywhere, while nothing first-party moves. If an app ever needs it: give imported writes a source kind of their own and one origin per import commit; that removes the hardest rules (imported dots sharing `Commit(C)` with a commit-form C's own dots, multi-origin imports). The earlier design is in git: `git log -S 'Import commit' -- spec/permissions.md`.

## Patterns
- **Grant on a thing**: ad-hoc share of one or a few things (a box of over 1 KB per actor, and a rotation after each of any of its actors', so not per note in a folder).
- **Shared mint admin** (spreadsheet): one thing is the mint admin of everything, all writers edit everything, removal by the list rule.
- **Root thing**: a minimal root thing whose admins are a few accounts; an organization's shared spaces, chats and docs are minted with the root, or a thing minted with it, as admin. Root admins can remove anyone below; a departing founder is an admin removal; a shared space can shed the account that minted it.
- **Shared tag** (notes/tags.md): the tag is an actor; things keep their record and each gets a grant for the tag (a rotation per thing after each removal from the tag), sub-tags get the same grant so rosters nest; writers may also mint things with the tag as admin. A grant per person on each thing does not work: a thing goes under the tag's unit only when the tag may read it.
- **Chat**: notes/chat.md. **Realm**: notes/tags.md.
- **Participation needs write**: a blind store takes content only with a writer's stamp, so a shared space's participants are writers of the space's thing; a writer removing a strong releases what only it held (spec/sync-set.md §3).

## Public content
A pattern; needs no core mechanism. A public site off live osis data needs something holding the key to render: (B, the default) a rendering gateway, a node reading the thing as the public, serving HTML; (A) a link plus a static JS reader (invisible to search engines); (C) the grant to the public itself, by which anyone runs a gateway. Who wrote it, along which paths, is then public and stays so: a dedicated publisher identity that writes snapshots hides it. Deletion is best effort.

## Anonymous writing
Not a priority; needs no machinery beyond commit-form dots. Network, timing and style leaks apply to all.
- Pseudonym: a fresh actor with its own key, joined via a link or grant; the granting admin may record pseudonym -> account in admin-only data.
- Known writers, unlinkable edits: several people share one key actor that has write on the thing, in commit form. Any of them can purge any of its edits, and its edits made offline die at its removal.
- Re-publisher: a node the writers trust re-signs their edits under its own identity.

## The last admin
Principle: **a thing goes adminless only by a call that says so.** The rule is the API's (notes/api.md, The last admin): a local confirmation, nothing on the wire. A timed admin grant counts as no untimed admin because it is a removal already written: counted, a thing would go adminless on a date with nobody saying so. Built as `apply::validity::leaves_no_admin`, called from the writer rules of every local role commit (`check_content_rules`), so every flow writing grants goes through it; `Engine::leaving_adminless` (from `osis`'s `leave_adminless` option on `grant`, `set_role` and `leave`) lets it through.
- **No reader judges it**: two concurrent leaves (each seeing the other standing) leave a thing adminless, as a deliberate leave would; two admins removing each other leave one (the earlier removal applies). A remover's own path is covered by the writer's leaving out (notes/write-path.md §1, L3; notes/reference-models.md, paths 46).
- An adminless thing: its actors read and write as granted, nobody grants (but by may-grant grants) or writes admin-only aspects, nobody destroys it by request (purge needs admin); only its record's `expires` ends it.
- A sharer leaving a thing reached through its own link would leave the link's thing K adminless (K's only admin is its record grant): `Osis::leave` refuses before writing anything unless meant.

## Admin-only aspects
The `^` marker in the AK (spec/data-model.md §2): a delta of one needs admin, judged by validity like content with admin in place of write (spec/validity.md §2.2), from the AK alone: no wire bytes, no schema. Engine: `write::required_role`; osis-perm reads each delta's required role as its fact's `needs` (`paths::content::Fact`). A lowering's list covers `^` aspects with the role parts, else an admin lowered to write would lose every `^` write. Tests: `history::hostile::an_admins_aspect_is_an_admins_to_write`, `history::removals::only_an_admin_vouches_for_a_setting`.

## Role history
- **A role commit writes one thing.** Changing roles on several things is several commits made in one transaction, each whole without the others. So a thing's readers and blind stores never see in its roster what else was changed. Sharing, links, joins and removals all work so.
- **No role aspect is snapshotted**: every role commit is held whole, and a node that starts holding a thing fetches and judges all of them (notes/test-scale.md Scale). What each says of keys goes once the keys are spent (spec/keys.md §9); its grants stay.
- A thousand-member chat after a few thousand joins and leaves has about 10^4 role writes of some 370 B, and 34 B per commit a list names. Joining does work linear in that. A write at the end of it and its arrival do not.
- The `roles.0` state keeps a marker per ended entry and pages past 3 KB. Nothing reads that state (the roster is the timeline's), so dropping it is the fix if it ever matters.
- **Rejected: roster snapshots.** A write anywhere below may rest on any grant of write ever made and its list, so those must stay for good: it saves 1.1 to 2.6 times for writers' rosters, and a much-used roster's snapshot does not fit a blob. The list that does grow without bound is one removal of a heavy writer (issues/removal-list-cost.md).
