# Spec rewrite
> Summary: Plan for rewriting spec/ once forks land (notes/priorities.md item 4): what makes today's spec hard to use (dense, duplicated, out of order, rules patching rules, with examples), the target files with one principle each, the glossary's home, what moves to notes, the rules that look like carve-outs with a simpler candidate each, and the order of pieces, who writes and checks each, and how code citations follow. Delete this issue when the rewrite is done.
> Priority: normal
> Tags: spec

The goal (Tess): a spec that is simple, as short as it can be without being dense, and laid out so an agent finds the rule it needs and understands it. It is checked against the old spec for lost substance, but no review adds carve-outs back. Problems found may be fixed. A change to API-visible behaviour or significant performance that is not a clear improvement goes to Tess. A spec change that adds implementation complexity is a warning sign.

## 1. Diagnosis
Today: 19 files, 640 KB, about 2,500 `§` cross-references and 3,600 parentheses. The sync files (spec/sync.md and its area files) read best: each has a principle and the rules follow from it. The core files (permissions, crypto, commits) read worst.

**Dense.** Many bullets carry a rule, its exceptions, its reason, its consequences and three citations in one sentence of 100+ words.
- spec/permissions.md §2.3 May-grant grant: the rule, then four sub-bullets that say which `secrets.0` and `keys.0` shapes keep its exemption.
- spec/commits.md §4 Pending storage and Outside the node closure: each one paragraph mixing a definition, the storage bound, the hostile-input bound and the timing.
- Inline citations repeat on every use of a term ("(spec/keys.md §11 Encrypting under)" appears dozens of times). Rough count: the citation parentheticals alone are 50-60 KB.

**Duplicated.** One rule is stated, restated and patched in several files:
- Destruction and close: spec/history.md §11 (piece 4 merged the commits and permissions copies), spec/permissions.md §1.5 Close, spec/keys.md §2 Closed, spec/sync-judgement.md §5.
- Expiry: spec/history.md §9, spec/sync-store.md §6.
- Ephemeral holding: spec/data-model.md §2, spec/commits.md §2, spec/sync-compaction.md §2.
- Stubs: spec/sync.md §3, spec/sync-set.md §2 Stubs, spec/permissions.md §4 Stub.
- `signers.0` rules: spec/data-model.md §9 restates spec/permissions.md §2.4 Key grants.
- Bounds on hostile peers: spec/sync-hostile.md §1 restates bounds each area file already states.

**Out of order.** Terms are used before they are defined, across files.
- spec/permissions.md §1 leans on the timeline, frontiers and Close before the old section 5 defined them; key secrets (crypto) and key duties (permissions §3) sit in two files that cite each other on every line.
- spec/commits.md §1 lists header fields defined in permissions (frontier, adminless mark, own-cover mark) and crypto (blind).
- spec/wire.md holds rules, not just bytes ("a writer MUST use this form then", spec/wire.md §4), and its messages section (§11.2, 28 KB) restates what spec/sync-streams.md and spec/sync-opens.md say the messages do.

**Rules patching rules.** A clause added to answer a case found by a model or seed, read as one more exception rather than a better rule.
- spec/keys.md §3 Freezing: a frozen keyset, then a node through M deriving the frozen epoch whatever the box says, then "where the keyset names no derived epoch at that epoch of M, every derived epoch at it is frozen too … named by no frozen keyset". Three layers for one case (a hostile freezer).
- spec/commits.md §4 Judged alone, bad by itself: "a `keys.0` write of a keyset recording a keyset left out with no cause": a format rule patching Left out's causes, which patch Seal.
- spec/validity.md §5.1 Trust set, Dispute: the reach-back clause for two or more lowerings each dropping another.
- spec/keys.md §11 Encrypting under: four blocking clauses, a fifth for a holder's epoch whose secret the node lacks, "by a box" against "by a departure", then exceptions for logging and for own self-removals.
- spec/keys.md §8 Floors: carry rule, boxing rule, Low floor, Dropped, the tip add, Re-added without history, a party's floor along a cycle of authors.
- Two kinds of rule are mixed: **judgement** (a function of held data, alike at every node: validity, current epochs, covered) and **duties** (what one node does and when: rotate, re-seal, snapshot, log). Several patches are duties written as if judged (spec/validity.md §1.8 The list: "No reader checks any of this"; the adminless mark, which "only that check reads").

## 2. Target structure
**Every file** has: title, `> Summary`, a one-sentence **Principle**, then **Properties** (what a user, app developer or other node relies on), then rules in dependency order (a term is defined before it is used, in that file or one listed before it in spec/overview.md). Within an area, **judgement** (functions of held data) comes before **duties** (what a node does, when). Style rules for every piece:
- One rule per bullet; one place per rule. Another file needing it cites it once, by section and name.
- A term links to its definition at its first use in a section, not at every use.
- No reasons, examples or consequences unless the consequence is the property. They go to the area's note.
- MUST only for what a test or a peer can check. A writer's check no reader judges is marked as one, briefly, or moves to notes if it binds no format.
- A fact that makes a property untrue makes the property the weaker one (notes/principles.md, No "limits").

**Files**, in reading order. "From" names where the content is now; sizes are today's and the estimate after (prose rewrite only, before any carve-out is replaced).

| file | principle (owns) | from | KB now → after |
|---|---|---|---|
| overview | cross-cutting properties, threat model, conventions, file map, glossary index | spec/overview.md, spec/sync-hostile.md §2 (as weaker properties) | 6 → 9 |
| data-model | every datum is an aspect of a thing; values are canonical CBOR (things, tids, AKs and markers, types, values, large values, hashing, references and what counts, core schema as a list pointing to each aspect's owner) | spec/data-model.md | 21 → 15 |
| versioning | formats only grow; what a node cannot read it parks | spec/versioning.md | 5 → 4 |
| crdt | one merge rule: later stamp wins, resets prune; join is a lattice (stamps, grammar, join, prune, presence, read, encodings, slots, paging, diff, gone and dead writes) | spec/crdt.md minus undo duties | 73 → 55 |
| commits | a commit is one signed, atomic set of deltas; each delta judged alone (header, kinds, dot forms, verification, pending, apply, order independence) | spec/commits.md §1-§4 | 30 → 22 |
| history (new) | a body drops only as covered, by expiry, by purge or as invalid (setting, bodies and deaths, covered, own replaces, forgetting, keep bounds, signals, purge, destruction, expiry, undo, listing) | commits sections 5-7, permissions section 6 (purge rights) | 65 → 32 (done: 48) |
| permissions | a role reaches only along stated paths of grants (roles, holders, keys and the public, paths, mint admin, close, grant writes, effective role) | spec/permissions.md §1-§2 | 22 → 16 (done: 20) |
| validity (new) | validity is a function of the held commits: the walk orders grant writes, a lowering's list keeps what it names (the walk, content, addenda, re-grant, evidence of a commit, invalid deltas) | spec/validity.md §3 (evidence of a commit), old section 5 | 39 → 26 (done: 31.6 → 31.2) |
| keys (new) | rotating needs only the role to rotate; a node encrypts only under an epoch that covers every departure it knows (epochs, derived and boxed roles, boxes, history, floors, names, established and current, departures, blocked, holders and seal, rotation duties, re-seal, lost access, retain, passing on) | old crypto sections 3-4 and 5 (Passing on), old permissions section 3 | 88 → 45 (done: 80 → 73) |
| crypto | suite 1 and its derivations (primitives, signatures, kdf table, wraps, sections, path entries, hashes, links, agility) | old crypto sections 1-2, 5-7 | 18 → 12 (done: 13) |
| links | a link is an actor K granted on the target and a link key L holding a role on K; redeeming is a may-grant grant by L (link, redeem, joiner's leave, finalize, locators) | permissions §6, sync-set §4 | 8 → 7 (done: 9.4) |
| sync | the one kind of node; holdings; each area's principle | spec/sync.md | 10 → 8 |
| sync-set, sync-store, sync-opens, sync-judgement, sync-compaction, sync-deposits, sync-streams, sync-status, sync-transport | as today's area principles (spec/sync.md §4) | the same files; logging certificates, copies, stubs and Stranded from spec/permissions.md §4 go to sync-judgement and sync-store | 186 → 140 |
| wire | byte layouts and constants only | spec/wire.md minus rules and message semantics | 71 → 52 |

Total about 640 → 445 KB from deduplication, citations at first use and reasons moved out; replacing the carve-outs of §3 should take it under 400. Accounts, an arrangement no node judges, went whole to notes/accounts.md (The arrangement). spec/sync-hostile.md goes: its bounds live in the areas that bound, its "what a hostile peer can do" becomes weaker properties in overview and the areas.

**Glossary.** The spec stays self-contained: each spec term is defined once, where its rule lives. spec/overview.md gets a glossary index: one line per term, a few words and the defining section. notes/terms.md keeps only what the spec does not: which words never to use and why, words of the API and apps, and how to write; it points to the spec glossary instead of restating definitions. tools/policy.py `dead_words` stays the enforcement.

**What goes to notes.** Reasons and rejected options to the area's existing note (notes/keys.md, notes/epoch-derivation.md, notes/removal.md, notes/addenda.md, notes/certificates.md, notes/crdt.md, notes/data-model.md, notes/sync-reasons.md, notes/deletion.md); worked examples there too; "a hostile writer can …" analyses (spec/commits.md §4, spec/sync-hostile.md §2) to notes/test-security.md or the area note; costs stay in spec only as a stated property ("work in proportion to …"), never as an estimate. A note already saying it means the spec text goes, not moves.

## 3. Carve-out candidates
Each to decide during the rewrite of its area. Where the candidate changes behaviour it is its own design job (model first, then spec and code together, gated), not part of a prose piece. Marked **Tess** where it touches API-visible behaviour, a promised property or significant performance.
1. **Role commit shapes** (spec/commits.md §2: at most one grant change, with listed exceptions, which "bind the writer" only): allow any grant writes in one commit, each judged alone, one frontier covering every hop the commit lowers.
2. **Five kinds of grant write** (explicit, end, finalize, self-removal, may-grant grant, each with its own frontier, question and verdict rules): two kinds, writes that take a hop down below what the writer owns (carry a list, judged) and writes that only give up what already ended or the writer's own (no list, put nothing in question).
3. **Retain encoded as `until` 0** (spec/permissions.md §2.2, "A removal says retain or erase"): an explicit retain flag on the removal.
4. **Key grants in their own aspect** (`signers.0`, with its own value and reset rules): one roster aspect keyed by holder (thing, key or the public).
5. **The adminless mark** (spec/permissions.md §1.6 The last admin): no reader reads it, so it leaves the wire; the last-admin check is a writer's local confirmation, described in notes/api.md.
6. **The list's algorithm** (spec/validity.md §1.8 The list, `end(F)`): state only the property a writer must keep (a list never names what would take its own authority) and move the procedure to notes.
7. **Frontier over `MAX_LIST_BYTES`** (leave out plain content, then purge requests): a frontier is always a chunk tree, bounded only as any header list.
8. **Own-cover snapshots** (mark bit, a validity clause, "only the writer drops under it"): check whether the frontier can name forgotten commits through the writer's existing snapshot instead.
9. **Addenda** (spec/validity.md §2.3 Addenda: a second validity fixpoint, writer duties keyed to a wall-clock window): keep only if content a lowerer had not received must survive; else that content is lost unless re-granted (**Tess**: a promised property).
10. **Made by right** (spec/validity.md §2.5 Re-grant: a parallel notion of authority counting dropped parts): a path's first point is its first applied grant at the role.
11. **May-grant grant boxes** (spec/permissions.md §2.3 May-grant grant, its shape exemptions): its boxes judged as a re-seal by its author would be, with no separate shape rule.
12. **Freezing** (spec/keys.md §3 Freezing, frozen keysets, junk freezes; issues/junk-freeze-costs-a-rotation.md): the first grant outside M boxes the current derived epoch as it stands and makes the role boxed; its next rotation is random and due at the first node that may rotate. Drops frozen keysets and the unkeyed and junk cases; costs a rotation per first share by a non-writer, which a junk freeze already costs. Model: core/test/tla/freeze.
13. **Derivation depth** (`MAX_CHAIN_DEPTH`, composing derivations): derive only from random epochs (issues/derivation-one-hop.md).
14. **Left out with causes, Re-key, Reported, holder keys in Stranded** (spec/keys.md §12 Left out; spec/permissions.md §4 Stranded): no record of who was left out; a current holder with no box at a usable epoch is re-sealed by the one re-seal duty, and its node asks with a plain Stranded message (issues/left-out-holder-waits-for-a-writer.md stays the weaker property).
15. **Blocked** (spec/keys.md §11 Encrypting under): one definition: an epoch is usable when it covers every departure the node knows and every box it holds names a keyset not superseded; else the node rotates if it may, or waits. The by-a-box and by-a-departure split, the logging exception and the own self-removal exception go or follow from it.
16. **Key upkeep duties** (re-seal, history add, tip add, low floor, withdraws, orphaned, knowing re-key, re-key: each "at the end of a complete pass, a node that may rotate …"): one upkeep duty run at the end of a complete pass: rotate what is not usable, box current holders lacking a usable epoch, add history a holder lacks.
17. **Floors** (spec/keys.md §8 Floors): a grant without history is a fresh read epoch whose history carries nothing; a history box never carries an epoch below the new epoch's floor; the new epoch's floor is the greatest of the holders it boxes. Check that Low floor, Dropped, the tip add and Re-added without history then follow or go.
18. **Lost access timing** (ordinary loss, `until` passing, own self-removal: three waits with different rules): one wait: a complete pass of each unit begun after the loss was judged, or `LOST_HEARD_WAIT_MS`.
19. **Retain** (spec/keys.md §16 Retain: ways, a least fixpoint over holders, client reads through mint admins): retain only through the node's own grant or a holder it reads directly (**Tess**: a promised property).
20. **A forgotten commit's name** (spec/history.md §12 Forgetting): a purge names a delta by its stamp only; the writer resolves an ID to a stamp before writing.
21. **Two own replaces** (spec/history.md §6 Own replaces: a commit drops once two own replaces are held): one own replace covers as a snapshot does, once past its keep bounds.
22. **Could hold the right** (spec/commits.md §4: a separate authority notion, used by forgetting): use the request's validity as judged.
23. **The witness** (spec/history.md §11 Destruction: standing order over mintings): destruction is the earliest of the record's `expires` and the first held request on `created.0` holding the right; what travels is the record and those requests.
24. **Ephemeral superseded parts** (spec/sync-compaction.md §2 Superseded parts: a drop rule for plain ephemeral commits with `expires`): ordinary own replaces cover them; no rule driven by presence alone.
25. **Logged again once** (spec/sync-judgement.md §4: per-source ground kept in peer records): check whether "a node never logs again what a peer deleted with a standing right" plus tombstones gives the bound.
26. **Sharing point** (spec/sync.md §1: once one always one; a thing followed without its record counts as one): a sharing point is a thing whose roster holds a grant other than its record grant, judged on what is held now.
27. **Map keyed and keyless records** (spec/crdt.md §3.2, §5.6: removals carry the key only in role-class aspects): one record form everywhere.
28. **`MAX_DELTA_BARE`** (spec/crdt.md §3.3 rule 7): a longer delete or move is refused whole, as the code does; lifting the bound by paging bare runs is the open option.

## 4. Plan
**When:** after forks land, so spec/validity.md §5 Forks and spec/validity.md §5.5 Box records are already gone.

**Pieces, in order.** Each is one prose-editor worker (opus; the worker prompt plus the Prose editor standing job), then a fresh reviewer, landing before the next starts where it defines terms the next uses.
0. **Tooling**: done. tools/spec_remap.py rewrites citations from its TABLE of old (file, §) to new (file, §), choosing among a split section's targets by anchor text and listing what it cannot place, a citation of a section the spec at HEAD lacks included. Every citation it should follow is in a form it reads: `spec/<file>.md §N`, or a bare `§N` after one in the same paragraph or under a Rust file's `//!` header citing one (a bare `§N` with neither is skipped silently, so write the file). Test names carry no `_spec_<file>_<n>` tail. The unlanded branch `Binnacle-filter-design` still has tailed names and shorthand: if it lands, strip them as main's were and run the remap tool on it.
1. **Skeleton**: done. spec/overview.md holds the properties, how to read the spec, the file map (with where each skeleton file's rules are now) and the glossary index; spec/history.md, spec/validity.md, spec/keys.md and spec/links.md hold Summary, Principle and headings only (forks a placeholder heading, validity §7); notes/terms.md holds usage only. Each later piece fills its files, updates its map row and glossary lines, and drops *skeleton*. spec/sync-hostile.md §2 stays for piece 7, which turns it into weaker properties.
2. **data-model and versioning**: done.
3. **crdt** (reviewer knows core/test/crdt-model): done.
4. **commits and history**: done (spec/commits.md §1-§4 23 → 20 KB, history 65 → 48 KB). Left for later pieces: spec/sync-compaction.md §2 restates ephemeral forgetting and holding, spec/sync-judgement.md §5 restates destruction; What a held thing needs and A released thing (spec/history.md §12) are node-closure rules that may read better in spec/sync-set.md. Still dense, several rules to a bullet: spec/history.md §3 Floor, §8 Without the header, Falling and Re-snapshot, §11 Witness, §12 A released thing; §5 and §10 both use the label Never received; the Determined property claims arrival-order independence for every rule, though waiting for the setting and forgetting depend on sync passes.
5. **permissions, validity, links**: done. First session: spec/permissions.md §1-§2 rewritten under subsections, An `until` passing moved beside Lost access, links to spec/links.md; carve-outs 1-5 and 11 change behaviour or the wire: left as design jobs. Second session: old permissions section 5, the evidence-of-a-commit parts of §4 and crypto §4 Foreign to spec/validity.md (31.6 → 31.2 KB: the rules were already terse; the size is in the walk and the fork rules, kept verbatim in spec/validity.md §5 for the fork build to replace). Carve-out 6 kept as a compressed procedure; 7-10 change behaviour: design jobs. spec/permissions.md §4 (evidence of a unit, copies, certificates, stubs, Stranded) waits for piece 7.
6. **keys and crypto**: done. crypto §3-§4, §5 Passing on and permissions §3 into spec/keys.md (80 → 73 KB), ordered so each term is defined before use (holders for keys and holders' keysets before names, history, floors, established, departures, blocked, sealing; the duties last); spec/crypto.md keeps suite 1 with a kdf table (§3) and is renumbered (§4 blobs and wraps, §5 hashes and links, §6 agility); box records went verbatim to spec/validity.md §5.5. The size is in the rules themselves: carve-outs 11-18 all change behaviour and stay design jobs. "Cut" names both a grant without history (spec/keys.md §8) and a lowering below a delta's need (spec/validity.md §2.1), and a copy's cut (spec/permissions.md §4): one word should go.
7. **sync files**, with spec/sync-hostile.md folded away and the evidence parts from piece 5 placed.
8. **wire** last: layouts named as the other files now name them; rules moved out.
9. **Read-through**: a fresh agent with no notes reads the whole spec once as an implementer and answers about 40 questions drawn from code citations (which rule decides X, where); each answer must be one place. Misses become fixes.

**How to write** (from reviewing pieces 2 and 3: trimming alone leaves a file dense): each section opens with its rule in one sentence; one rule per bullet; parentheses only for pointers; no chains of "so", "but", "where"; each rule stated once (not again in Properties and a section). Rewrite from what the rules must guarantee, then check each old rule is stated or implied.

**Before splitting a section**: bare citations of it (a spec file and § with no rule name after) cannot be placed by the remap tool. A piece that splits a section first names the rule at each bare citation (from the citing code or text), as its own commit, then splits. A catch-all row (phrases None) sends every citation no phrase matches to one target: pieces 4 and 5 sent invalid-delta rules to spec/history.md §2, undo's listing rules to §14 and old walk and content rules to the parents spec/validity.md §1 and §2, about 600 citations fixed by hand afterwards. Give a catch-all row only the section most unnamed citations really mean, and narrow to a subsection, never to a parent that has subsections.
**Checks per piece.**
- **Reviewer, old against new**: given the old sections (`git show <base>:spec/…`) and the new text. It lists each old rule the new text neither states nor implies, as: implied (fine), an intended change (must be in the piece's commit message and, for code, an issue), or lost (restore it as a simple rule, or raise the design question). It never asks for a carve-out back: an old exception the new rule does not produce is a candidate change, not a defect. It also checks one rule in one place (grep the new files for restatements) and principle and properties first.
- **Mechanical**: `tools/land` policy passes: doc_refs, `spec_anchors` (tools/spec_map.py --uncited --gaps: every MUST anchored, every test anchor naming text of its section; the RULES table updated in the same commit), dead_words, bookkeeping. The remap tool left nothing unplaced.
- **Behaviour**: a prose piece changes no code, so tests and models stand; a meaning change found while rewriting either matches the code (then the code was right and the old spec wrong) or gets an issue naming the rule and the code that differs. Rule changes from §3 are design jobs and run the gate.

**Citations kept consistent.** Code cites 144 distinct (file, §) pairs in about 8,000 places (core, libs, cli, tools, core/test models and TLA READMEs, vectors' `spec:` lines); notes and issues about 1,700. Each piece adds its rows to TABLE in tools/spec_remap.py and runs it (`python3 tools/spec_remap.py`) over the whole tree in its landing commit, so main never holds a pointer to a moved section. Anchors are rule text: a reworded rule turns its tests' anchors stray, which `--gaps` reports and the piece fixes by copying the new phrase. The hard-coded pointers in tools/policy.py and RULES in tools/spec_map.py move with their sections. After the remap, the piece runs `python3 tools/spec_map.py --placement <its spec files>` and reviews every citation it lists against the citing text, fixing each misplacement in the landing commit; the list is too noisy to gate (terms and narrow guess from shared words), so it is a step of the piece, not of policy. The table and the remap tool are deleted after piece 9.

**Size of the work**: pieces 2, 3, 7 and 8 fit one session each; 4, 5 and 6 are the large ones (6 may need two). The §3 design jobs are separate and may run beside later prose pieces.
