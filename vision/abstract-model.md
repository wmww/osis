# Abstract Model
This is a birds eye view of osis. It doesn't define the exact API or every edge case, and doesn't go into implementation at all, but covers the concepts and terms needed to understand what's going on.

## Architecture
The osis API allows applications to store, query and listen for changes to osis data. A `node` (generally an instance of [osis `core`](../core/)) implements the API. Nodes sync with each other in a mesh network. Each node locally stores the data it syncs. The permission system offers fine-grained control for which nodes have access to what data. The node software can be embedded in an app, a system service or running on a server.

### `Thing`
A thing is a generic container of aspects, equivalent to an entity in ECS terminology. Things are the atomic unit of sync, permissions and referencing. Each thing has a permanent and globally unique 192-bit `tid` (thing ID), commonly displayed as 32 base64 URL characters. All things are fundamentally "made of the same stuff". They have no immutable characteristics aside from their tid.

### `Aspect`
An aspect attaches data to a thing. Each aspect is a key/value pair, with at most one aspect of a given key per thing. Aspect keys are compact strings containing name, version and other metadata. Aspects are comparable to components in ECS terminology.

An `AK` (aspect key) is a short string containing an aspect's name, namespace (if any), version, and other properties. TODO: specifics.

An aspect may be signals or values:
- `Value aspect`: an aspect which, if present, has a current value. Most data in osis is held by a value aspect.
- `Signal aspect`: per-thing channel for values representing actions/events.

And an aspect (value or signal) may be durable or ephemeral:
- `Durable aspect`: default, stored to disk.
- `Ephemeral aspect`: held in memory, stricter limits may apply.

TODO: review durable vs ephemeral and why this distinction is actually important.

### `Schema`
A schema declares aspect keys, their types, versioning info, etc. Schema are written in a domain-specific language, stored in .osis files and generally compiled into apps. An aspect has an AK defined in a schema, and a `value` of the `type` the schema defines. Types may be self-referential, which allows values to be arbitrarily nested. A single thing may contain aspects defined in multiple schemas. A node does not reject aspects from unknown schemas or with incorrect types at sync, but reading or writing them may produce an error.

## Data

### Reference graph
A value may contain a `ref`/`reference` to a thing. A reference may be `strong` or `weak`. The graph of things directly and indirectly accessible via strong references is known as the root thing's `closure`. Each node has a `node root` thing, and its closure determines which things are stored and synced by the node. When the node's root closure no longer contains a thing that thing is garbage collected on that node.

### `Commit`
A signed, semi-atomic change/action applied to one or more aspects of one or more things. A commit is composed of `delta`s. A delta applies to a single aspect of a single thing, and may be an `edit` to a value or a `fire` of a signal. Each delta is authored by a specific actor. A commit is semi-atomic because each delta is only applied if it is judged valid and applicable to a synced thing (and may be unapplied later if judged invalid), but all valid and applicable deltas of a commit are applied at once. Node state converges once they sync and accept as valid the same set of commits, regardless of what order they arrived.

### Data merging
Values use conflict-free replicated data types (CRDTs), but apps don't need to worry about this. Two simultaneous edits (or edits when two nodes are disconnected) are merged without user intervention. For some types this just means the most recent write wins based on claimed timestamp (there is no meaningful way to merge two cases of an enum). Others, especially containers and strings, merge changes. Data merges recursively, strings inside map values merge just as top-level strings.

### History
History may be accessible for a variable amount of time, configured both per-thing and per-aspect. History may be accessible forever, for a duration after the committed value is replaced, or not at all (default). Signals cannot be "replaced", so are simply accessible for the history duration after they are fired. Accessible history is exposed via the API. Since history is per-aspect, different deltas of the same commit may be kept accessible for different durations. Changes to history settings apply retroactively (old deltas are immediately inaccessible when history is shortened/eliminated, and currently accessible deltas may be kept accessible for longer than initially expected if history is lengthened).

A delta falling out of the history window is *not* a guarantee the item is immediately or permanently deleted, but it does mean (disregarding edge cases like a history change being later judged invalid) the delta will no longer be available via the API. This is true even if the history window is later lengthened.

### `Purge`
When synced, a valid purge triggers a prompt, permanent deletion of data. A purge targets a specific aspect of a single thing. A purge may delete a specific delta, all edits (API-accessible or not) which have been replaced before the purge, or the whole aspect. Purges of a delta are refused locally for deltas not in accessible history. Deltas may be purgeable by an admin of the thing, an admin or the author (as long as the author is still a writer) or any writer (as determined by a setting baked into the original delta). Purging an aspect/all history of an aspect requires admin. Restoring a purged value locally is impossible, but if a purge is later judged invalid *and* the value is still available on another node it may be re-synced.

A purge-on-replace setting may be applied per-thing or per-aspect (like history). This causes old data to be immediately purged when replaced, can be overridden per-delta and doesn't apply retroactively. Purge-on-replace takes effect regardless of any history setting.

### `Expiry`
A delta may have an expiry time. This timestamp is baked into the commit and cannot be edited later, so it and its validity can't become detached from the delta. Like purge, expiry guarantees deletion at the specified time. When a delta that contributes to a current value expires, the value becomes what it would have been if the expired delta had never been made.

An expiry setting can be applied per-thing or per-aspect (like history). This causes deltas to have an expiry based on the time they were created, can be overridden per-delta and doesn't apply retroactively.

## Permissions
Things granting roles to actors and nodes holding roles on things and actors forms the permission system. Accessing and editing thing data requires a role on the given thing. Roles are granted on things to actors. Nodes have roles on things based on the actors they have roles on, and how they get roles on actors depends on the actor type.

### `Actor`
Actors may be `owned` (by a thing) or `freestanding`. An actor has an `actor ID` (not a tid) and is not itself a thing.

#### `Owned actor`
A thing may own 0 or more owned actors (generally 0 or 1), and owned actors may be added to a thing by an admin at any time. An owned actor is permanently tied to its owning thing at actor creation. Admins may also remove owned actors, which permanently deactivates them. Nodes with a ≥read role on a thing get up to that role on actors owned by that thing, and thus have up to that role on any thing which has granted a role to that actor. In other words, if thing X owns actor A, and A is granted a role on thing Y, a node with ≥read on X has min(node's role on X, A's role on Y) role on Y. Grants are thus recursive.

#### `Freestanding actor`
A freestanding actor is not attached to a thing. Admin on a freestanding actor comes from knowing its immutable private key. Each node has a root freestanding actor, which its other roles generally flow from.

### `Role`
Each role has a superset of the capabilities of previous roles. The roles are:
- `sync`: allows receiving the data but not decrypting it.
- `read`: allows decrypting.
- `write`: allows editing/firing signals.
- `admin`: allows editing permissions and other admin-only data.

### `Grant`
The act of giving an actor a role on a thing is called a grant. Admins of a thing may make grants on it up to and including admin. A thing may grant the same or different roles to any number of actors. Things are minted with one actor granted admin, and often require no additional direct grants. Granting to an actor requires no role on that actor.

### `Deputize`
A grant has a deputation level of `none`, `limited` or `viral`. A deputized grant allows the granted-to actor to grant other actors up to the same role as itself. Limited allows granting with deputize: none, and viral allows granting with none, limited or viral.

### `Revoke`/`Lower`
Grants may be revoked or lowered (changed so the same actor has a less powerful role). Admins of a thing may revoke/lower any grant up to and including admin. Admin on an actor allows revoking/lowering grants to that actor of any role (called a `self-revoke`/`self-lower`).

### `The public`
The public is implemented as a freestanding actor with a well-known private key. It may not self-lower/self-revoke, but otherwise is treated as a normal freestanding actor.

### `Fork`
Actors and things may [fork](./forks.md) in some situations.

## `Sync`
Connected nodes sync changes to the things they have in common. Nodes with the `sync` role on a thing sync only metadata and encrypted data, without getting the keys to decrypt it. Things sync along with the subset of their closure they hold at least `read` on, so a node can receive a new thing when a strong reference is added from a thing it already syncs.

### `Blind store`
A node with only the sync permission may sync a thing and its closure without being able to read its data. We say it keeps it in a blind store. A node may gain or lose read on a thing, and thus its closure may start or stop being synced as a blind store.
