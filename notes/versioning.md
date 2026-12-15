# Versioning: conventions and rationale
> Summary: Schema evolution above spec/versioning.md: transitions between old and new forms, which form to write, hard changes, a worked example, what is built.

Before a release none of this constrains today's formats: they change in place.

Many apps and app versions share data like a file format. Users do not always upgrade, and nodes of different versions must sync. Every breaking change needs a path no harder than reusing an ID with a new meaning.

## Core against convention
The core does four things (spec/versioning.md): IDs are never reused, structs are open with defaults given by the reader, a checker tells additive changes, and what cannot be interpreted is kept. Everything below is a convention over ordinary writes. It can change without touching stored data.
- Writers emit the oldest format version that fits, so one upgraded node strands nobody unless it uses a new feature.
- Defaults are never written and never change.

## Transitions
A **transition** is an old form, a new form, and conversions both ways, declared by `succeeds` from the new items to the old. The conversions live in app code.
- **Additive change**: new IDs, no transition.
- **New representation**: add items with new IDs. Both forms stay writable.
- **Which one to read**: the new form, unless the old carries a newer timestamp, as an old app has then written since. This is deterministic, so it converges. A new form equal to its default has no timestamp and reads as "use the old form".
- **Removing an item** reserves its ID. Do it only once old readers no longer matter.

## Which form is written
An app update must never by itself change what is stored. Per write:
- **old only**, where the conversion back is exact or close enough: the default. Old apps stay fully useful.
- **new only**, where the value cannot be expressed in the old form.
- **both**, where the old form is a useful approximation and old readers still matter.

Two nodes deciding differently leave a mix that reads correctly. Where the new form is used, old apps see stale data on that item. Nothing can do better.

## Hard changes
- **Inline data that becomes things** (tasks): a read cannot mint. Add a field holding a reference, and convert an element when a user edits or shares it, never in bulk.
- **Whole redesign**: an import, once its writers have moved on.
- **Enums**: cases are never removed. A new case is a value old readers cannot express, so where they matter it goes into a succeeding item.
- **The same ID with a new meaning**: never. No checker can catch it.
- **A new required field**: give it a default, or make a succeeding struct.

## Worked example
v1 has `task { 1 title: string, 2 done: bool }`. v2 wants a status enum and shareable tasks.
- Add `3 status: option<status>`. v2 reads status and falls back to done; it sets done from status. Only blocked tasks look wrong to old apps.
- Add `4 ref: option<strong>`, converted per task when shared. An old app's edit of the inline copy wins when newer.

## Rejected
- Conversion code or a lens language in the schema format, or mirroring between forms done by the core.
- A generated `Unknown` case: apps cannot do anything useful with it.
- The schema written into every thing that uses it.
- A type hash in each delta: a node types a key by the schema it holds.

## What is built
The DSL (notes/data-model.md) and the additive checker, which nothing runs on a schema file yet (issues/schema-compat-check.md). No code reads `succeeds`: the read rule and the choice of form to write are not built.
