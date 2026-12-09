# osis Abstract Model

## Concepts
These are what application developers are expected to understand, and may appear in the API.
- **Node:** an instance of the osis software that manages its own data and keys.
- **Core:** the library that implements a node and the API. Does not include the app, the CLI and other software built on the API.
- **Value:** raw data. Has a type. May contain arbitrarily deep nestings (in the case of a recursive type), but may not be recursive/self-referential.
- **Type:** cleanly maps to types in Rust and other languages. May be recursive.
- **Reference/Ref:** A tid stored in an aspect, and tracked by osis.
  - **Referrer:** the thing containing the reference.
  - **Reference Target:** the thing being referred to.
  - **Strong ref:** syncs the target thing along with the referrer (where possible), and prevents the target being garbage collected as long as referrer is retained.
  - **Weak ref:** points without pulling the target into the referrer's closure or preventing it from being garbage collected.
- **Closure** (of a thing): itself, and all the things reachable by strong references from it.
- **Role:** a level of permissions held on a thing. Each role is a superset of the permissions of the previous role.
- **Actor:** a thing with the actor aspect, which allows it to be granted a role.
- **Grant:** a specific role held on a thing by an actor, key or "the public".
- **Client:** anything using the osis client protocol to reach a node, on the same machine or another.
- **Schema:** a file defining aspects and their types. Uses a DSL and the .osis file extension.

## Architecture
The osis API allows applications to store, query and listen for changes to osis data. A node (generally an instance of [osis core](../core/)) implements the API. Nodes sync with each other in a mesh network. Each node locally stores the data it syncs. The permission system offers fine-grained control for which nodes have access to what data. The node software can be embedded in an app, a system service or running on a server.

## `Thing`
In osis a thing is a generic container of aspects, and the unit of sync, permissions and referencing. Each thing has a permanent and globally unique 120-bit tid (thing ID), commonly displayed as 20 base64 URL characters. An entity in ECS terminology.

A `tid` (Thing ID) is a permanent and globally unique 120-bit ID. It's formatted as 20 base64 URL characters.

## `Aspect`
An aspect attaches data to a thing. Each aspect is a key/value pair, with at most one aspect of a given key per thing. Aspect keys are compact strings containing name, version and other metadata. Comparable to a component in ECS terminology.

An `AK` (aspect key) is a short string containing an aspect's name, namespace (if any), version, and other properties. TODO: specifics.

An aspect may be signals or values:
- `Value aspect`: an aspect which, if present, has a current value. Most data in osis is held by a value aspect.
- `Signal aspect`: per-thing channel for values representing actions/events.

And an aspect (value or signal) may be durable or ephemeral:
- `Durable aspect`: default, stored to disk.
- `Ephemeral aspect`: held in memory, stricter limits may apply.

TODO: review durable vs ephemeral and why this distinction is actually important.

## Schema & types
A schema specifies aspect keys, their types, versioning info, etc. Schema are written in a domain-specific language, stored in .osis files and generally compiled into apps. Aspects should generally have keys defined in included schema, and values of the type the schema defines. A single thing may contain aspects defined in multiple schemas. A node does not reject aspects from unknown schemas or with incorrect types at sync, but reading or writing them may produce an error.

## Reference graph
Aspect values may contain references to other things. A reference may be strong or weak. The graph of things directly and indirectly accessible via strong references is known as the root thing's closure. Each node has a node root thing, and its closure determines which things are stored and synced by the node. When the node's root closure no longer contains a thing that thing is garbage collected on that node.

## `Commit`
A signed, semi-atomic change/action applied to one or more aspects of one or more things. A commit is composed of `delta`s. A delta applies to a single aspect of a single thing, and may be an `edit` to a value or a `fire` of a signal. A commit is semi-atomic because each delta is only applied if it is judged valid and applicable to a synced thing (and may be unapplied later if judged invalid), but all valid and applicable deltas of a commit are applied at once. Node state converges once they sync the same set of commits, regardless of what order they arrived in.

## Deletion
osis supports prompt, permanent deletion.

A `purge` targets a specific aspect on a single thing. A purge may delete a delta, all the deltas by an author, or the whole aspect. Purges apply to not just accessible history, but also any preserved-but-not-accessible deltas (inaccessible deltas may be preserved for implementation detail reasons). Deltas may be purgable by an admin of the thing, an admin or the author (as long as the author is still a writer) or any writer (as determined by a setting baked into the delta). Purges can obviously only be applied once synced, and while restoring a purged value locally is impossible if a purge is later judged invalid and the value is available on another node it may be re-synced.

A delta may have an `expiry` time. This timestamp is baked into the commit and cannot be edited later, so it can't be judged invalid where the delta applies or become detached from the delta. Expiry also guarantees deletion at the specified time.

## History
History may be accessible for a variable amount of time, configured both per-thing and per-aspect. History may be accessible forever, for a duration after a commit, for a duration after the committed value is replaced (the intuitive meaning of "one month of history"), or not at all (default). Accessible history is exposed via the API. Since history is per-aspect, different deltas of the same commit may be kept accessible for different durations. Changes to history settings apply retroactively (old deltas are immediately inaccessible when history is shortened/eliminated, and currently accessible deltas may be kept accessible for longer than initially expected if history is lengthened).

A delta falling out of the history window is *not* a guarantee the item is immediately or permanently deleted. but it does mean (disregarding edge cases like a history change being later judged invalid) the delta will no longer be available via the API, even if the history window is later lengthened.

To default to guaranteed deletion a specified time after a edit/fire, an expiry setting can be applied per-thing or per-aspect. This causes an expiry time to be baked into commits by default, and changing this setting does not retroactively apply to old commits. The purge-on-replace settings can also be used to keep edits only until they are replaced. Also baked into commits and overridable per-commit.

## Permissions
A holder holds a role on a thing. Holders may be other things, keys or "the public" (anyone with access to the thing). A role grants the holder rights to interact with the thing. A thing may have any number of holders with the same or different roles. Each role is a superset of previous roles. The roles are:
- `sync`: allows receiving the data but not decrypting it.
- `read`: allows decrypting.
- `write`: allows editing/firing signals.
- `admin`: allows editing permissions and other admin-only data.

In addition to its role, a holder may be given `may_grant`, which allows that holder to grant other holders up to the same role as itself. Roles may be used indirectly—a holder on a thing which itself has a role on another thing may act on the latter with the minimum role of the chain.

## Sync
Connected nodes sync changes to the things they have in common. Nodes with the `sync` role on a thing sync only metadata and encrypted data, without getting the keys to decrypt it. Things sync along with the subset of their closure they hold at least `read` on, so a node can receive a new thing when a strong reference is added from a thing it already syncs.

## Data merging
Values use conflict-free replicated data types (CRDTs), but apps don't need to worry about this. Two simultaneous edits (or edits when two nodes are disconnected) are merged without user intervention. For some types this just means the most recent write wins (there is no meaningful way to merge two cases of an enum). Others, especially containers and strings, merge changes. Data merges recursively, strings inside map values merge just as top-level strings.

## `Dispute`
Admins may remove other admins, so two admins may remove each other. This situation cannot be trivially resolved, and so creates a dispute. A node always takes a side in a dispute, and a user may change the side taken. Heuristics (such as the order conflicting commits were received) inform a node's decision of which side to take. In some cases a side is clearly preferred (eg a node will take the side where it keeps admin) and so the node will take it silently. In other cases it's not clear which side is preferred and so the node attempts to surface the decision to a human.
