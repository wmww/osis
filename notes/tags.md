# Tags and realms
> Summary: Two conventions of the first-party apps for grouping things, neither known to core: a tag collects things by reference and administers nothing; a realm has roles on things for its members. Sharing each, what is built (osis-account `Realm`), what is open.

Whether users should see one word for both, or realms only as the face of things that are mint admins, is open with Tess.

- A thing is what its aspects say, and may be several kinds at once. There is no `kind` aspect.
- There are no folders. Any thing can be in any number of tags or realms, and they nest as a graph. Users are never asked to move things between containers.
- Generic aspects are core's (`name.0`, `body.0`, `tag.0`: schema/core.osis). Order or position inside a tag is the app's own.

## Tags
A tag is a thing with `tag.0` and `holds.0`, usually with a name. It tags what its `holds.0` references. An app's internal containers carry no `tag.0`, and generic tools do not list them.

**Why the reference is on the tag** and not a set of tags on the thing: a reader can then tag a thing it cannot write, and one account's tags never reach the thing's other readers.

### Sharing a tag
- A reference grants nothing, so sharing a tag alone shares no contents. The app grants the tag's actor a role on each thing it holds, now and for each added later.
- **Only what you may share**: that grant needs admin or may-grant on the thing. Something shared with me read-only is not shared on with my tag, and the app should show what is left out.
- Cost: a few KB per thing once. When a member is put out, the tag's actor gets new keys at once, and each thing a new key of its own when next written, where its writer has heard.
- Adding a thing to a shared tag, or sharing a full one, changes who sees what. First-party apps ask for confirmation showing who will see it.

## Realms
A realm is a thing marked `realm:realm^.0`: its membership is managed by its users, not tied to chat. Joining gives access to what the realm's actor has roles on. It is three things, as an account is (notes/accounts.md, The arrangement): the thing with its members, its actor, whom others grant and see, and a home. A thing without the marker is no realm.
- **Members** are the actors with a role on its thing, accounts or other realms. Only members see who they are.
- **Nesting, overlap, cycles and a realm as a role inside another** ("mods" holding admin) all follow from ordinary grants to the realm's actor. Nothing in core is realm-specific: keep it so. Nobody outside a realm can list who reaches a thing through it: an app shows the realm.
- **An account is a realm** whose members are the person's nodes. Letting someone into it lets them into everything the account reads, so a space to share is another realm.
- **Contents** an app shows are what the realm's home holds.
- The marker is admin-only, so a writer cannot un-realm it. The name is the ordinary `name.0`, which writers may change.
- Joining gives write by default. A revoke leaves the member its copy by default, since silent loss of one's own messages reads as data loss. Revoking a node's role on an account erases.

**Realm and tag are two markers** because apps do different things with them. A thing minted in a realm has its actor as mint admin and is shared through it. A thing put in a tag is only referenced. One thing may carry both.

Built: schema/realm.osis and osis-account's `Realm`, with profiles and contacts (notes/accounts.md, Contacts).

**Open**: the management screen (members, invite links, contents, sub-realms, which realms have a role on a thing). Large realms with many pure readers (notes/chat.md).

## Conventions
- A document made of parts (slides) gets an actor, mints its parts with it and references them. Share the whole; do not depend on sharing parts.
- Times come from commits, never from aspects.
