# Tags and realms
> Summary: The two conventions for grouping things: a tag collects things by reference and administers nothing; a realm holds roles on things for its members. Why neither needs a core rule, sharing each, what is built (osis-account `Realm`), what is open.

Whether users should see one word for both, or realms only as the face of things that are mint admins, is open with Tess.

## Common ground
- A thing is what its aspects say, and may be several kinds at once. There is no `kind` aspect.
- There are no folders. Any thing can be in any number of tags or realms, and they nest as a graph.
- Users are never asked to move things between containers: a thing keeps its tid, and sharing is a grant.
- Generic aspects are core's (`name.0`, `body.0`, `tag.0`: schema/core.osis). Order or position inside a tag is the app's own.

## Tags
A tag is a thing with `tag.0` and `holds.0`, usually with a name. It tags what its `holds.0` references. An app's internal containers carry no `tag.0`, and generic tools do not list them.

**Why the reference is on the tag** and not a set of tags on the thing: a reader can then tag a thing it cannot write, and one account's tags never reach the thing's other readers.

### Sharing a tag
- A reference grants nothing, so sharing a tag alone shares no contents. The app grants the tag a role on each thing it holds, now and for each added later.
- **Only what you may share**: that grant needs admin or may-grant on the thing. Something shared with me read-only is not shared on with my tag, and the app should show what is left out.
- Cost: a few KB per thing once, and one rotation per thing below the tag when a member leaves, made when next written.
- Adding a thing to a shared tag, or sharing a full one, changes who sees what. First-party apps ask for confirmation showing who will see it. That is a guideline for apps, not a rule of the API.

## Realms
A realm is a thing marked `realm:realm^.0`: user-managed membership, not tied to chat. Joining gives access to what the realm holds roles on. A holder without the marker is machinery of an app (a node, a link's thing, a client) and is never listed as a realm.
- **Members** are its holders, each with a role. Members may be accounts or other realms. A member's role on something the realm holds is the least along the path.
- **Nesting, overlap, cycles and a realm as a role inside another** ("mods" holding admin) all follow from ordinary grants. Nothing in core is realm-specific: keep it so.
- **An account is a realm** whose members are the person's nodes. It is their home: letting someone into it lets them into everything the account reads, so a space to share is another realm.
- **Contents** an app shows are what the realm references.
- The marker is admin-only, so a writer cannot un-realm it. The name is the ordinary `name.0`, which writers may change.
- Joining gives write by default. A removal leaves the removed member its copy by default, since an honest client cannot force erasure and silent loss of one's own messages reads as data loss. Removing a node from an account erases.

**Realm and tag are two markers** because apps do different things with them. A thing minted in a realm has it as mint admin and is shared through it. A thing put in a tag is only referenced. One thing may carry both.

Built: schema/realm.osis and osis-account's `Realm`, with profiles and contacts (notes/accounts.md, The account library).

**Open**: the management screen (members, invite links, contents, sub-realms, who sees a thing through which realm). A writer referring to its own profile from a thing it writes in. Large realms with many pure readers (notes/chat-cases.md).

## Conventions
- A document made of parts (slides) is the mint admin of its parts and references them. Share the whole; do not depend on sharing parts.
- A shared thing is held by a reference from something the minting node holds (spec/sync-set.md §2).
- Times come from commits, never from aspects.
