# Ideas: what could be added
> Summary: Features nobody is missing yet, each with what is known of it: waking a phone, taking a thing back with a key on paper, links in texts that count as references, blind stores following references, templates, the CLI's help. Not defects. What the API lacks is in issues/api-deferred.md.
> Priority: low
> Tags: sync, transport, perm, engine, schema, cli, tess-call

**For Tess**, none before alpha: each of these is hers to want. Where a choice comes with it, it is named.

## Waking a phone
A phone with no live connection needs a peer to wake it through its platform's push service, without that peer learning that all it asks for belongs to one phone. For each unit the node gives a handle: its push token sealed, with fresh randomness, to a push proxy. On a new entry the peer hands the handle to the proxy, which sends an empty push, and the node syncs. The peer sees unrelated handles, the proxy tokens and never units; together they can link units by timing. UnifiedPush needs no proxy, iOS does. The store's root key must be readable while the phone is locked.
- **To choose**: who runs and pays for the proxy; does every write wake a device, or only marked ones, where the peer sees which matter?

## Taking a thing back with a key on paper
A key written down is one admin among others: it serves once every node is lost, and loses to any admin that revokes it first. Commits alone cannot make it stronger: an owner who takes the thing back, and a hostile admin who added a key and takes it over, sign the same. What could tell them apart is time at each node: adding such a key tells every admin's user, any admin may cancel for a while counted from each node's own receipt, and after that only such keys revoke it. Until all have passed it, that is a fork like any.
- **To choose**: should it be stronger at all? Then how long the wait is. At zero, whoever holds an admin's device for a moment wins; at infinity only a key the thing was minted with counts.
- **Open**: a role that no admin can revoke, where admins are equal; what a node that syncs later counts from.

## A link in a text as a weak reference
Tess wants `osis://<tid>` in a string or text to count, so that backlinks find a note that names a thing. By plain matching: `osis://` and a tid, but not `osis://link/...`, in the current state. It keeps and syncs nothing, and a false match costs one backlink. An edit updates matches near it, never the whole text; a match may cross a chunk of a large string. Index rules: notes/engine-refs.md.

## Blind stores that follow references
G's actor has only sync on T, and G refers to T strongly. Who reads G then keeps T in a blind store. Who keeps G itself in a blind store does not, as it reads none of G's references. Tess wants that it does. Putting T into G's unit would make writers of G vouch for what they cannot write (spec/sync-set.md §2). So it needs G's own data to tell such a node which other units to keep.

## Templates
A schema could name bundles of starting writes, which creating a thing from one makes in its first commit, recorded nowhere. Against it: two ways to create a thing where plain writes are one.

## The CLI's help
How values are written, the JSON mapping and the exit codes stand in notes/cli.md. They belong in `osis help values`, `json` and `exit-codes`, with the tests of cli/tests/it/syntax.rs reading them there, and gone from the note.
