# Old words still in the code
> Summary: What the pass over the code has to rename to vision's words, with the new names, and the old concepts still built, whose words wait for their own change.
> Priority: normal
> Tags: naming

One job, with nothing else in flight, no behaviour changed. The words: notes/terms.md; what each old one became: tools/old-words.toml. An entry there with `in` is refused in the texts alone: once the code is clean, drop its `in`. Read each use: a search by phrases misses most.

## To rename
| Old | New | Where |
|---|---|---|
| **box**, **boxed** | a **seal**; **sealed** | `BoxKey`, `HistoryBox`, `Secrets::boxes`, core/crypto/src/boxes.rs (`seal_box`, `open_box`, `public_box`, `open_public_box`, `BoxSlot`), core/keys, core/engine/src/keys/, core/test/vectors. The byte layouts and the kdf labels stay |
| **actor key** | **sealing key** | `ReadKey::actor_key`, comments |
| **removal**, **self-removal** of a grant | **revoke**, **self-revoke** | `flows::Removal`, `self_removal`, `may_remove`, `remove_joiner`, the `osis` API and its docs, roles-model, tests. A collection's or a reference's `remove` stays |
| **node thing** | **node root** | identifiers, comments, API docs |
| **roster** | a thing's **grants** | identifiers, comments, API docs |
| **holder** | **actor**, or say what holds what | comments, test names; `holds.0` is another thing |
| **group** | the commit's **part** on a thing, in a header | `Group` (core/commit, core/proto); then core/perm/tests/it/paths/close.rs ("groups that hold roles"), `engine::group` (macros declaring a module's indexes and memos), expiries and pages in core/crdt, core/commit/src/groups.rs (a blob's expiry and what a purge leaves). Best left with no use at all in core: each keeps the word alive |
| **frontier** of a lowering | its **list** | `frontier` in schema/core.osis, `Header::frontier`, modules, comments. A snapshot's `Frontiers` (spec/crdt.md §8) is another thing |
| **purge right**, **right holder** | who **may purge** | `holds_right`, `judge_right`, comments, roles-model |
| **kept history**, **keep at least**, **compaction snapshot**, **role-class**, **examined again** | **accessible history**, **keep bound**, **snapshot**, **role part**, **judged again** | comments, tests |
| **parked** for a commit ahead of the clock | **pending**; parked is what this build cannot read | engine tests |
| **epoch**, **keyset** | **key** | comments, test names |
| **host** for the shared dogfood node | the shared **node** | tools/dogfood-member.sh, with its unit and directory names |
| **roster**, **holders**, **removed**, **removal** in promise names | **grants**, **actors**, **revoked**; `removal-final` is about elements and stays | the `[id]` lines of notes/promises.md with every `// promise:` |

## Texts still to do
spec/overview.md, permissions.md, validity.md, keys.md and links.md, once grants have no end time (issues/drop-expiring-grants.md). Headings there that carry an old word are pointed to from code: "Who sees the roster", "Self-removal", "By its own self-removal". Then add "spec/" to each `in` of tools/old-words.toml.

## Old concepts
Still built, so their words stay until they change: never call one by a new name.
- **May-grant**, one flag where vision has three levels: issues/deputize.md.
- **Verdicts, seeds, drops, audits**: words of the old role walk, in notes/reference-models.md, Findings (paths). They go with it: issues/roles-model-old-walk.md.
- **Finalize**, `until`: issues/drop-expiring-grants.md.
