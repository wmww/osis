# What is idle costs disk alone
> Summary: Study: what each idle commit and thing costs in memory today and who holds it, why none of it has to be there, the design (what is at rest is rows; what moves finds what rests on it by an index), what osis-perm may keep, and the path. osis-perm's part is tried; the rest is not.

**Measured** = a run at n and 10n. **Read** = from the code. **Guess** = neither. The probes and the trial are on the local branch `idle-memory-trial`, not for landing.

**No promise of vision/perf.md or of the memo has been found that cannot be kept.** One would be *carried* otherwise. An idle commit's verdict is right today because it remembers what it read. With nothing remembered it is right only if each thing that moves names all it reaches. That is the weak point of the design, and Checked below is the answer to it. It is untried.

## Today
One node by itself, test profile, so debug builds' small extras are in. Left out: the harness's disk in memory and its crypto ledger. Bytes live after a start; after a run they are alike but for the caches.

| kept by | an idle commit | an idle thing (one small value) |
|---|---|---|
| engine: followed values and their reads | 7.8 KB | 24.9 KB |
| sync: followed values and their reads | 5.6 KB | 20.2 KB |
| followed values the probe could not tell apart | 0.1 KB | 3.5 KB |
| their answers, in memos and stamped maps | 2.7 KB | 11.0 KB |
| engine: indexes, what it judged of each commit | 2.7 KB | 8.1 KB |
| change stamps and other parts of rows | 2.0 KB | 7.1 KB |
| osis-perm | 1.6 KB | 7.9 KB |
| sync: its own maps | 1.1 KB | 3.2 KB |
| decoded headers | 1.0 KB | 3.2 KB |
| stamps of the store's rows | 0.5 KB | 1.4 KB |
| **all** | **25 KB** | **about 91 KB** |
| the same on disk, rows | 9 KB | 14 KB |

- **Beside it, bounded**: decoded commits and the store's pages, 16 MB each.
- **A cache with no bound**: `Core::states` keeps each aspect's decoded state once touched, about 15 KB a thing after a run, none after a start.
- Two nodes that sync: about 21 KB a commit and node. The 60 KB of before counted both nodes and the caches.
- **So** a thing with a hundred commits costs about 2.5 MB, ten thousand things 0.9 GB, ten million 0.9 TB (worked out from the table, not run).

**A start** judges all of it again, linear in both (measured, counted at 1000 and 3000 commits, 300 and 1000 things). For each commit: its header decoded, its facts given to perm, about ten engine tables, two judgements of sync, and about 38 store rows read, 30 of them by sync's read. About 1.2 ms a commit, 6 to 11 ms a thing, on a busy machine. Two thirds or more is sync coming to rest after the open. Its peak was not measured: the harness holds the run's memory beside it.

## Who asks, and how often
| kept by | who asks | could the store give it |
|---|---|---|
| a follower of a settled commit | nobody, until what it read moves | needs no keeping: what moved finds it (below) |
| perm's facts of a write | that write's judgement, and a role or key change, by range | yes. The write's judgement is handed the facts already (`judge_as`) |
| perm's role commits, acts and ranks | every judgement on that thing | yes, a thing at a time (tried) |
| metas, headers, `by_aspect`, `by_thing` | every step, for the commits and aspects it is about | yes: most have a row, or follow from the commit's |
| sync's `moved`, `decided`, `arrived` | a judgement that waits for a pass | only while one waits |
| the sets over all things (pending, the sync set, whom the node acts as) | every step | the step asks too much. It needs them of one thing |

Nothing was found that is needed whole at every step.

**What a lookup costs** (measured, an index of a million rows): 2.6 µs in the store with its page in the cache, 1.2 µs in a map, 166 µs where the page has to be decrypted. An apply's 320 index reads (notes/committed-views.md) are mostly of one thing, so about 1 ms, and a few cold pages. That note rejected indexes in the store for speed; for memory that has to be weighed again.

## The design
**What is at rest is rows. What moves finds what rests on it by an index, and that is judged again from the store, acted on, and let go.**

At rest: its verdict agrees with what is held, and it waits for nothing. What is not at rest (a pending commit, one waiting for a pass, a missing part, an act owed) is followed in memory as now, and has a row that says so.

**What reaches a commit at rest**, and how it is found (read):
| what moves | finds |
|---|---|
| a grant, or an actor's keys | perm says of which grant or key, and from when to when: two indexes, by (thing, author, place) and (author, key, received) |
| a word or a list | the commits it names |
| a snapshot that comes, falls or goes | its aspect, up to it in time |
| a purge | the commits it names |
| a history setting | its aspect or thing |
| a thing that enters or leaves a unit | the thing's commits |
| an entry here or at a source | the blob's own row, to its commit |
| time | an index by the time something ends |

**Checked**: the memo system goes on recording what a judgement reads. In tests each read has to be one from which the index leads back to what is judged. A missing way fails at the first judgement that reads so, not at the rare move that needs it. This is what the map by hand lacks that was turned down for starts.

What becomes of:
- **A start**: the rows of what is not at rest, and no more. Nothing at rest is due after a crash, as a change and what it makes due land together. Sync's work left over between steps needs a row for that. After a change of the code that judges, everything is judged once, as the index is rebuilt now.
- **A role change on a thing with a million commits**: reads the index over the commits of the actor concerned, as now, and judges these one at a time. It holds none of the others. Where the actor wrote most of them, it costs that, as its list does.
- **An idle node**: what it is connected to, and the caches.

### Turned down
- **Answers with what they read kept in the store** (what the issue on starts proposed). About 71 reads a commit, each to be written, indexed and dropped again, and change counts in every container. It adds the most and deletes nothing.
- **One answer for a range or an aspect.** Commits of one aspect differ in author, place and cover, so the answer is a list of them again.
- **Forgetting only what is cheap to work out.** The reads cost more than the answers, and what says that one is due is the reads.

## osis-perm
The rules for its builder: issues/design-pass.md, Steps, 4.

**Tried** with today's perm, in its own random worlds: per thing, a perm given that thing's role commits, its words and the successions, and no content, with what the node keeps of its trust. It reads every act and every write on that thing as the whole perm does, on every side, at the end of each of 30,000 worlds (which met 426 open forks and 2,045 of keys on their way). With the successions left out it fails at once.

**Not shown**: what has to be read of the thing behind an actor, to know whether who made a succession is in. Among people with nodes rivals are too rare to tell: 2,600 stories agree whether or not that is given. By the code only rivals ask it. To be held in the new model.

**It found a fault of keeping a reading as commits come and go** (run). In 3 of 17,575 stories with somebody who makes things up, a thing read alone differs from the perm that went on, and agrees with a perm given everything again, as a restart does. So what is astray is the kept one: issues/perm-kept-reads-otherwise.md. A reading worked out from what is held cannot go astray so.

**Why no content** (read): a write's validity is judged from its header already. What perm keeps of each write serves to find it again by range, to make a revoke's list, and for snapshots that speak for others, which go (notes/studies/snapshots.md, Design 1).

**Found beside it** (read): the record of what a node trusts lists every thing ever read (`Kept::read`) and is written whole as that moves, so each new thing writes the names of all.

## The path
Each lands alone. Gains are for a commit and a thing; those of 1 to 3 are measured as what goes, if nothing comes in its place.
1. **osis-perm rebuilt so**: 1.6 KB and 7.9 KB, and a fifth of an open's time. Deletes `Store`, `MemStore`, `Facts`, the carriers, and the engine's second copy of the grants (`Held`).
2. **A table follows only what it can say something of** (built, after the table above was measured): `asks` the commits that lack a part, `purge grades` the requests. 0.8 KB a commit and a thing, and two tables fewer to go through at a start (measured). Three others stay, as no index has just what they can speak of:
   - `redeliver`: a commit matters while it lacks a part, or is neither held nor pending, or has a blob opened short of a check. Three places would have to remember it.
   - `carriers`: a held commit has to be judged as it is forgotten, for its rows to go.
   - `vouches: fallen`: any commit may fall. Which did, perm says, so it goes with steps 1 and 3.

   Left: a bound for `Core::states`.
3. **Validity at rest**: 0.7 KB, and the trial of the design with its check. Perm names what it moved already, so its index is there. If the check cannot be made simple, the design falls here, cheaply.
4. **The other engine tables and rows** the same way: about 7 KB and 30 KB (guess).
5. **The engine's indexes, metas and headers read from their rows**: about 6 KB and 18 KB (guess), and most of the open.
6. **Sync's read and status**: about 8 KB and 30 KB (guess), and most of a start.

## Open
- **What a blind store calls for.** As one joins, each body a unit must hold is judged toward it. Found by comparing the unit's log with what the source shows, perhaps. No clear answer.
- **While a fork stands**, one stamp covers the sides of all things (issues/work-grows-past-change.md). By index it has to be by thing.
- **An index by time** of when a commit's verdict turns: what has a row already was not listed.
- **The sets over all things** in sync (`opens`, `status`, the sync set): each has to be asked of one unit. Not read in full.
