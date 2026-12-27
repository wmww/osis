# Old words still in the repo
> Summary: Words and concepts we no longer use: those still in the repo, with what removing each takes, and a list from each retired word to the current one, for reading old commits.
> Priority: normal
> Tags: naming

Never add a use of these. The current words: notes/terms.md. `tools/policy.py` (`DEAD_WORDS`, `ROLE_WORDS`) refuses most retired ones.

## The pass to make
One job over vision's words, the code and every text, with the renames that wait: issues/rename-removal-to-revoke.md, issues/rename-boxed-and-actor-key-to-seal.md, issues/rename-node-thing-to-node-root.md.
1. **The lists first**: notes/terms.md, this file and `tools/policy.py` say the same, by vision/. Today they do not: the table below turns **holder** into **actor** and the list under Gone turns **actor** into **holder**; notes/terms.md itself says "members". Old words come back through such texts, so one list is better than three.
2. **From Tess**: **group** is gone for good and keeps coming back. **roster** is now a thing's **grants**. **Inside** an actor or a thing, for having a role on it, is no concept. **team** is fine as an example, never in core outside tests and examples.
3. **To judge the same way**, by whether vision/ has them: **member**, **holder**, **reader** and **writer** as kinds, **ring**, **left out**, **box**, **taking** and **giving**, **may-grant** (vision: deputize), **finalize**, **record chain**, **side**. A concept that is needed and unnamed in vision/ goes to Tess as a proposal; one that is not needed goes.
4. Where a word can be told apart by a search, `tools/policy.py` refuses it. **group** in particular, best left with no use at all in core, as each keeps the word alive:
   - The old sense: core/perm/tests/it/paths/close.rs ("groups that hold roles"), and what a full read of the some 350 lines with the word turns up. A search by phrases misses most.
   - Of its own, by a look at each: `Group` in a commit's header, what the commit writes on one thing (spec/wire.md §4, core/commit, core/proto); `engine::group`, macros that declare a module's indexes and memos; expiries and pages in core/crdt. Another word for each: the header's is **the thing's part** or an entry.
   - core/commit/src/groups.rs says nothing of groups: it holds a blob's expiry and what a purge leaves.

## Still in the repo
| Old | New | Where | To remove it |
|---|---|---|---|
| **frontier** for what a lowering lists | its **list** (spec/validity.md §1.7) | `frontier` in schema/core.osis, `Header::frontier`, modules, comments, notes | rename the lowering's sense only: a snapshot's `Frontiers` (spec/crdt.md §8) is another thing |
| **purge right**, **right holder** | a request or node that **may purge** (spec/history.md §2) | `holds_right`, `judge_right`, comments, roles-model | rewrite each comment, rename the identifiers |
| **kept history**, **keep at least**, **compaction snapshot**, **role-class**, **examined again** | **accessible history**, **keep bound**, **snapshot**, **role part**, **judged again** | about a hundred files of code, tests and notes | reword where met, then refuse them |
| **parked** for a commit ahead of the clock | **pending**; parked is what this build cannot read | engine tests | reword |
| **host** for the shared dogfood node | the shared **node** | tools/dogfood-member.sh | rename with its unit and directory names |
| **holder** for whoever holds a role | **actor** | comments, test names, some notes | reword where met; `holds.0` is another thing |
| **epoch**, **keyset** for a key | **key** | comments, test names | reword where met |

When rewording, read each use. Never call an old concept by a new name: where the code still builds the old thing, keep its word until that changes.

## Gone
Old word, then what stands in its place.
- **Commits and paths**: actor chain, signing chain, author's chain: **path** (a chain of minted things is a **record chain**). signer: **author**. chain write: a write on the writer's own path. chain certificate: none, a commit states its path.
- **Roles**: demote: **lowering** (taking a grant away is **revoking** it; today's text says removal, issues/rename-removal-to-revoke.md); a link is **ended**. edge: **grant**, **grant write**. right: the **role**, named. standing admin: **untimed admin**. team, group as a holder: a **thing**. taken or accepted grant, grant signal, ticket: none, a grant belongs to the thing granted. removal notice, errand: none, a removal travels as **evidence**.
- **Who**: thief, stolen key, accomplice, ex-admin: **removed** admin or key. malicious: **hostile**. maker, minter: **rotator**, **sharer**, **sender**, **author** or **developer**.
- **Things**: first admin, base actor: **mint admin**. minted under X: **minted with admin X**. dependent and independent thing, promotion: none, a thing whose epochs are **derived** or **random**. owner key, reader actor, custody: none.
- **Actor** for a holder, a lost thing or the thing whose keys are meant: **holder** or **thing**.
- **Nodes**: account root: **account**. device: **node**. client actor, main actor: a **client's thing**, the **node itself**. host, server, keeper, blind or storage node: none, no node is a kind. node card, `reach.0`, saved peers: entries in `dial.0`.
- **Keys**: card, inbox, externally grantable: none, keys are read from a thing the holder has a role on. entry credential, entry box, claim set: **claim**. claim key of an epoch: **step key**. genesis seed: none. standing for keys: **tenure**. fork of an epoch: **concurrent epochs**. cut of history: **grant without history**.
- **Sync**: sync ID, label, several sync IDs: one **unit** per thing, named by its tid. owner of a sync ID: none. role entries of a thing: its **role parts**. synced group, subgroup, retainer, unsync: **node closure**, **unit**, **tag**, **release**. kept unread, keeping unread: **in a blind store**. upload: **logged**. cut of a copy, readable end: **excerpt**. ended open: **outdated**. cut off from the walk: **sourced away**. keys-open travel, held for keys, sealed copy: **stubs**. state digest, suspect flags: none.
- **Forks**: dispute, fight, admin dispute: **fork**. disputed write: **contested**.
- **Signals**: external signal, sealed fire, stranded notice: none, only writers fire; a stranded node sends a **Stranded** message.
- **Links**: public link, offer, saved invitation: **locator**. link actor: the link's **thing**.
- **Words about words**: accepted leak or limit: **a violation of the strict model**. a named limit: the weaker property itself. standing judgement: **judged again**. a delta that stands: **upheld**; a cause that stands: **in force**. `WallMs`: `Time`.
