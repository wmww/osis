# osis Abstract Model

## Concepts
These are what application developers are expected to understand, and may appear in the API.
- **Node:** an instance of the osis software that manages its own data and keys.
- **Core:** the library that implements a node and the API. Does not include the app, the CLI and other software built on the API.
- **Thing:** generic container of aspects. The unit of permissions, sync and referencing. An entity in ECS terminology.
- **Tid:** Thing ID. Permanent and globally unique 120-bit ID. 20 base64 URL characters when formatted.
- **Value:** raw data. Has a type. May contain arbitrarily deep nestings (in the case of a recursive type), but may not be recursive/self-referential.
- **Type:** cleanly maps to types in Rust and other languages. May be recursive.
- **Aspect:** key/value pair attached to a thing. Component in ECS terminology.
  - **Value aspect:** an aspect which, if present, has a current value. (most data)
  - **Signal:** an aspect representing an action/event.
- **AK:** aspect key. A short string containing an aspect's name, namespace (if any), version, and a few other properties.
- **Reference/Ref:** A tid stored in an aspect, and tracked by osis.
  - **Referrer:** the thing containing the reference.
  - **Reference Target:** the thing being referred to.
  - **Strong ref:** syncs the target thing along with the referrer (where possible), and prevents the target being garbage collected as long as referrer is retained.
  - **Weak ref:** points without pulling the target into the referrer's closure or preventing it from being guarbage collected.
- **Closure** (of a thing): itself, and all the things reachable by strong references from it.
- **Commit:** a signed, semi-atomic action. contains an arbitrary number of parts touching an arbitrary number of things.
- **Role:** a level of permissions held on a thing. Each role is a superset of the permissions of the previous role.
- **Grant:** a specific role held on a thing by something.
- **Holder:** what holds a role on a thing.
- **Actor:** a thing that may be granted a role.
- **Client:** anything using the osis client protocol to reach a node, on the same machine or another.
- **Schema:** a file defining aspects and their types. Uses a DSL and the .osis file extension.

### Architecture
The osis API allows applications to store, query and listen for changes to osis data. A node (generally an instance of [osis core](../core/)) implements the API. Nodes sync with each other in a mesh network. Each node locally stores the data it syncs. The permission system offers fine-grained control for which nodes have access to what data. The node software can be embedded in an app, a system service or running on a server.

### Things
In osis a thing is the unit of sync, permissions and references. Each thing has a permanent and globally unique 120-bit tid (thing ID), commonly displayed as 20 base64 URL characters.

### Aspects
Data is stored on a thing as a collection of aspects. Each aspect is a key/value pair, with at most one aspect of a given key per thing. Aspect keys are compact strings containing name, version and other metadata.

### Schema & types
A schema specifies aspect keys, their types, versioning info, etc. Schema are written in a domain-specific language, stored in .osis files and generally compiled into apps. Aspects should generally have keys defined in included schema, and values of the type the schema defines. A single thing may contain aspects defined in multiple schemas. A node does not reject aspects from unknown schemas or with incorrect types at sync, but reading or writing them may produce an error.

### Reference graph
Aspect values may contain references to other things. A reference may be strong or weak. The graph of things directly and indirectly accessible via strong references is known as the root thing's closure. Each node has a node root thing, and its closure determines which things are stored and synced by the node. When the node's root closure no longer contains a thing it's garbage collected on that node.

### History
TODO

### Permissions
A holder holds a role on a thing. Holders may be other things, keys or "the public" (anyone with access to the thing). A role grants the holder rights to interact with the thing. A thing may have any number of holders with the same or different roles. Each role is a superset of previous roles. The roles are:
- `sync`: allows receiving the data but not decrypting it.
- `read`: allows decrypting.
- `write`: allows editing/firing signals.
- `admin`: allows editing permissions and other admin-only data.

In addition to its role, a holder may be given `may_grant`, which allows that holder to grant other holders up to the same role as itself. Roles may be used indirectly—a holder on a thing which itself has a role on another thing may act on the latter with the minimum role of the chain.

### Sync
Connected nodes sync changes to the things they have in common. Nodes with the `sync` role on a thing sync only metadata and encrypted data, without getting the keys to decrypt it. Things sync along with the subset of their closure they hold at least `read` on, so a node can receive a new thing when a strong reference is added from a thing it already syncs.

### Disputes
TODO

### Data merging
Values use conflict-free replicated data types (CRDTs), but apps don't need to worry about this. Two simultaneous edits (or edits when two nodes are disconnected) are merged without user intervention. For some types this just means the most recent write wins (there is no meaningful way to merge two cases of an enum). Others, especially containers and strings, merge changes. Data merges recursively, strings inside map values merge just as top-level strings.
