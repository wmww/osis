# Old words still in the repo
> Summary: Words and concepts we no longer use: those still in the repo, with what removing each takes, and a list from each retired word to the current one, for reading old commits.
> Priority: low
> Tags: naming

Never add a use of these. The current words: notes/terms.md. `tools/policy.py` (`DEAD_WORDS`, `ROLE_WORDS`) refuses most retired ones.

## Still in the repo
| Old | New | Where | To remove it |
|---|---|---|---|
| **frontier** for what a lowering lists | its **list** (spec/validity.md §1.7) | `frontier` in schema/core.osis, `Header::frontier`, modules, comments, notes | rename the lowering's sense only: a snapshot's `Frontiers` (spec/crdt.md §8) is another thing |
| **purge right**, **right holder** | a request or node that **may purge** (spec/history.md §2) | `holds_right`, `judge_right`, comments, roles-model | rewrite each comment, rename the identifiers |
| **kept history**, **keep at least**, **compaction snapshot**, **role-class**, **examined again**, **whole replace** | **accessible history**, **keep bound**, **snapshot**, **role part**, **judged again**, **own replace** | about a hundred files of code, tests and notes | reword where met, then refuse them |
| **parked** for a commit ahead of the clock | **pending**; parked is what this build cannot read | engine tests | reword |
| **sid**, `Sid` | `Tid`, `unit_tid` | osis-sync's test harness (`harness/sid.rs`) | rename, then refuse it |
| **host** for the shared dogfood node | the shared **node** | tools/dogfood-member.sh | rename with its unit and directory names |
| **`sync.0`**, **delete keys** | heads by current epochs, deletes by a head write key (spec/sync-store.md §3) | notes/write-authority.md and notes/representation.md, as rejected designs | nothing: labelled |
| **`holds.0`** beside role **holders** | none yet | schema/core.osis and everywhere | Tess: one word for two unrelated things; no better name proposed |

When rewording, read each use. Never call an old concept by a new name: where the code still builds the old thing, keep its word until that changes.

## Gone
Old word, then what stands in its place.
- **Commits and paths**: actor chain, signing chain, author's chain: **path** (a chain of minted things is a **record chain**). signer: **author**. chain write: a write on the writer's own path. chain certificate: none, a commit states its path.
- **Roles**: demote, revoke: **lowering**, **removal**; a link is **ended**. edge: **grant**, **grant write**. right: the **role**, named. standing admin: **untimed admin**. team, group as a holder: a **thing**. taken or accepted grant, grant signal, ticket: none, a grant belongs to the thing granted. removal notice, errand: none, a removal travels as **evidence**.
- **Who**: thief, stolen key, accomplice, ex-admin: **removed** admin or key. malicious: **hostile**. maker, minter: **rotator**, **sharer**, **sender**, **author** or **developer**.
- **Things**: first admin, base actor: **mint admin**. minted under X: **minted with admin X**. dependent and independent thing, promotion: none, a thing whose epochs are **derived** or **random**. key actor: a thing minted with a key. owner key, reader actor, custody: none.
- **Actor** for a holder, a lost thing or the thing whose keys are meant: **holder** or **thing**.
- **Nodes**: node root, account root: **node thing**, **account**. device: **node**. client actor, main actor: a **client's thing**, the **node itself**. host, server, keeper, blind or storage node: none, no node is a kind. node card, `reach.0`, saved peers: entries in `dial.0`.
- **Keys**: card, inbox, externally grantable: none, keys are read from a thing the holder has a role on. entry credential, entry box, claim set: **claim**. claim key of an epoch: **step key**. genesis seed: none. standing for keys: **tenure**. fork of an epoch: **concurrent epochs**. cut of history: **grant without history**.
- **Sync**: sync ID, label, several sync IDs: one **unit** per thing, named by its tid. owner of a sync ID: none. role entries of a thing: its **role parts**. synced group, subgroup, retainer, unsync: **node closure**, **unit**, **tag**, **release**. kept unread, keeping unread: **in a blind store**. upload: **logged**. cut of a copy, readable end: **excerpt**. ended open: **outdated**. cut off from the walk: **sourced away**. keys-open travel, held for keys, sealed copy: **stubs**. state digest, suspect flags: none.
- **Forks**: dispute, fight, admin dispute: **fork**. disputed write: **contested**.
- **Signals**: external signal, sealed fire, stranded notice: none, only writers fire; a stranded node sends a **Stranded** message.
- **Links**: public link, offer, saved invitation: **locator**. link actor: the link's **thing**.
- **Words about words**: accepted leak or limit: **a violation of the strict model**. a named limit: the weaker property itself. standing judgement: **judged again**. a delta that stands: **upheld**; a cause that stands: **in force**. `WallMs`: `Time`.
