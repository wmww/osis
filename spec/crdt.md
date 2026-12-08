# CRDT
> Summary: How aspect state merges: stamps and dots, the delta grammar and its one byte form, join, prune and presence, un-merge, gone writes, death of a write, each merge encoding's state, read and ops, sequence placement, encoding slots, paging and snapshot deltas, structural diff.

**Principle:** one merge rule: every write carries a stamp, the later stamp wins, and a reset prunes every older write below it; join is a lattice.

## Properties
- **Convergence**: a state is the join of the writes held, and join is commutative, associative and idempotent, so the order, duplication and partial receipt of deltas do not matter.
- **Function of the valid writes held**: every read is a function of the writes a node holds, less those of invalid deltas and gone ones (§4.6, §4.7). A node that held and removed a write reads as one that never held it.
- **One byte form**: any two implementations encode a state, delta or snapshot byte-identically (up to a delta's nonce and its pages' blob IDs and keys) and read it identically. A delta carries nothing its own join would drop.
- **Removal is final**: a removed map entry or sequence element never shows again; only a new creation does.
- **No schema at join**: fragments say their encoding; a position written under several encodings keeps each and reads one (§7).
- **Any size**: a delta, state or snapshot of any size pages into blobs of bounded items (§8).
- Merge reads only the commit header fields of §2.4.

## 1. Model
- An **aspect state** is a tree of **fragments**, each of one merge **encoding** (§3.1) that fixes its state, join and read.
- A **position** holds one fragment: an aspect root, a struct field, an enum payload, a map entry's value or a list element's content.
- A **write** is the smallest unit of authorship: a register value, an element creation, a reset, or a flag, case, position or presence write. Each carries a **stamp** (§2.2).
- A write is never changed, only beaten by a later stamp or pruned by a reset.
- A **delta** is a fragment of the same grammar as a state. Applying it is join (§4.1).
- A **reset** is a stamp on a fragment or element. It prunes every write under it with a smaller stamp (§4.2).
- A reset is the only way anything is removed. A record left with no write goes.
- **Removal is final**:
  - a map entry or list element is **live** while its creation is held and no reset reaches it (§5.6, §5.7);
  - a write into an entry or element a reset reached stays in the state, hidden, until a reset prunes it, and never shows the entry or element again;
  - an enum payload shows only while its case is current (§5.4);
  - at a position such as a register, a struct field or an aspect root, the later write wins: one at or above a reset there shows (§4.2).
- **Read** is a deterministic function from state to an osis value (spec/data-model.md §4). Apps see only reads.

Notation: maps `{k: v}` in this file have int keys, sorted. The **writer** is the node producing a delta, a **reader** any node joining it.

## 2. Stamps

### 2.1 Sources and dots
A **dot** `(source, counter)`, counter ≥ 1, identifies one write for good and is the identity of the element the write creates.
- A delta's commit-level writes share one dot (§2.3).
- A dot's **source** minted its counter. It is one of the three below.
- `Commit(id)`: the commit itself, by its 32-byte ID. Counters run from 1 across all the commit's deltas, each aspect a disjoint range.
- `Session(tid, nonce)`: a session of author `tid` under a random 16-byte nonce. The author is the thing its commits are signed as (spec/permissions.md §1).
  - A new start is a new session. Two copies of one store running at once, or one restored from a backup, are distinct sessions.
  - A node also begins a new session, under a nonce no earlier session of it used, once a session-form write of the current one turns invalid (spec/sync-compaction.md §2).
  - Every content write, durable or ephemeral, uses the current session. Ephemeral writes with an expiry instead use a second session begun with it.
  - Counters are per (aspect, session), contiguous from 1 and never reused.
  - Counters are kept in memory only: a session leaves no counter behind.
  - A session-form commit carries its writes as its own. A snapshot carries them as foreign stamps (§8).
- `Derived(dot)`: a synthetic source, made only by the register embedding (§7) for several identities out of one register write `dot`. No writer writes it. Its counters start at 1.
- A commit writes in one form, marked once in its header (spec/commits.md §3).
- Every write belongs to the author of its dot, for attribution, frontiers and un-merge. A `Derived` dot's write belongs to the author of the underlying dot.

### 2.2 Timestamps and stamps
- A **timestamp** `ts` is one integer `wall_ms * 2^16 + logical`, `wall_ms < 2^47`.
- **Clock**: a node's clock is `max(own wall clock, last ts seen)` (spec/sync-streams.md §1). `logical` counts up within one `wall_ms`.
- Receiving a commit advances the clock to the commit's ts.
- **Parking**: a received commit with `wall_ms(ts)` more than `MAX_DRIFT` ahead of the receiver's wall clock is **parked**.
  - A parked commit is kept unjoined and counted as not received (§8 Frontiers) until the wall clock catches up. It is then joined.
  - A commit the node makes itself is never parked, whoever signs it.
- A **stamp** is `(ts, dot)`. Every write of a commit has the commit's ts.
- **Total order on stamps**: by ts, then dot. "Later", "greater" and "wins" mean this order everywhere.
  - Dots order by source kind (`Session` < `Commit`), then source bytes (tid and nonce; commit ID), then counter.
  - `(Derived(d), i)` orders as the sequence `(d.source, d.ctr, i)` against any other dot's `(source, ctr)`: right after `d`, below every other greater write.
  - Two different writes never compare equal, except commit-level writes sharing a delta stamp (§2.3) and one write's copies in several records of a map dot (§5.6).
- **Next stamp**: a node's next commit stamps above every stamp it holds, except the ephemeral commit that follows a durable one under its ts (spec/sync-compaction.md §2).
  - Every stamp a node holds has a ts at most that of a commit it applied. A snapshot carries none above its own (§8).

### 2.3 Counters and attribution
A delta's writes take counters from the range `[lo, hi)` of its source.
- **Commit-level writes** are register values, fragment and element resets, flag writes, case writes and presence writes. They all have the **delta stamp** `(ts, source, lo)`.
  - A delta holds at most one per register.
  - Against the delta's own reset they win by `>=` (§4.2).
- **Creations and position writes** are sequence, set and map element creations, bag contributions and position writes (§6.1). Each takes its own counter, the next in op order from `lo`.
  - The first creation shares `lo` with the delta stamp. The two meet only as a text element's char register, where a flag write wins the tie (§5.7).
- `hi = max(lo + 1, last counter + 1)`: every delta takes at least one counter.
- A reader checks that:
  - every own-source write lies in `[lo, hi)`;
  - every commit-level write has the delta stamp;
  - every own-source dot used as an element identity or anchor is in `[lo, hi)`, created here, or below `lo`.
- A counter repeated, other than by copies of one write in several records of a map dot, is a **forged copy**. It is joined by copy order (§4.1), not rejected.
- **Attribution**: a write belongs to the delta whose range holds its dot.
  - A `Derived` dot's write belongs to its underlying dot's delta.
  - In commit form, that delta is the commit's delta on the aspect.
  - An element's or entry's creation belongs to the delta of the element's dot.

### 2.4 What merge reads from the header
Merge reads only these header fields:
- the commit's ts;
- per delta, `(tid, ak, [lo, hi), delta hash)`, one delta per (tid, ak);
- the dot form: commit, or session with its nonce;
- the snapshot mark (§8): a snapshot carries only foreign writes and takes no counters;
- `expires` (§4.7).

## 3. Wire grammar
Deltas and snapshots are osis canonical CBOR (spec/data-model.md §5). A **delta** is `[nonce, Sources, Commits, Fragment]`, a 16-byte random nonce first; it is self-contained, and its hash covers the whole array. A **writer's delta** is one not marked snapshot.

### 3.1 Encodings
| id | name | for schema types | read |
|---|---|---|---|
| 0 | register | every scalar, reference, blob; default for int, float, string | the value |
| 1 | counter | `counter<int>`, `counter<float>` | sum of live contributions |
| 2 | max | `max<int>`, `max<float>` | max of live contributions |
| 3 | min | `min<int>`, `min<float>` | min of live contributions |
| 4 | struct | struct | struct |
| 5 | enum | enum (incl. option) | enum |
| 6 | set | set | set |
| 7 | map | map | map |
| 8 | list | list<T> | list |
| 9 | text | `text` (and `markdown`) | string |
| 10 | slots | none: a position holding several encodings (§7) | its chosen slot's |

- An unknown encoding id at any depth parks the whole delta (spec/versioning.md §2): kept as bytes with its header tuple and examined again after an upgrade.
- An `any` position (spec/data-model.md §3) has no encoding of its own: a write takes the value's kind's (map, list, set, enum; else register), recursively; kinds written at different times meet as slots (§7).

### 3.2 Grammar
```
Delta    := [nonce, Sources, Commits, Fragment]
Snapshot := [nonce, Sources, Commits, Fragment, Frontiers, Absorbed, Facts]   ; §8
Sources  := [Source*]                    ; foreign sources (§3.3 rule 1); each root table may be paged: [Link+], §8
Source   := bytes(31) | bytes(32) | [Src, ctr]   ; Session tid ‖ nonce | Commit ID | Derived of a Session or Commit dot
Commits  := [[Src, dwall, logical, base]*]
Src      := uint                         ; index into Sources; 0 = own (session form: the session; commit form: this commit), never stored
Ci       := uint                         ; commit index: 0 = this commit, i = Commits entry i
Dot      := ctr | [Src, ctr]             ; ctr alone: own source
Stamp    := Ci | [Ci, ctr]               ; Ci alone: that commit's base counter (own: lo)
R        := Opt(Stamp)                   ; reset
W        := Opt(Stamp)                   ; explicit presence write, §4.3
Anchor   := 0 | Dot                      ; 0 = HEAD
Value    := any osis canonical value

Fragment := Register | Bag | Struct | Enum | Set | Map | Seq | Slots
Register := [0, R] | [0, R, Stamp, Value]
Slots    := [10, Opt(Register), [Fragment*]]      ; §7
Bag      := [1|2|3, R, W, [Elem*]]
Struct   := [4, R, W, {field_id: Fragment}]
Enum     := [5, R, W, Case, {case_id: Fragment}]   Case := Opt([Stamp, case_id])
Set      := [6, R, W, [Elem*]]
Elem     := [Dot, R, Opt(Fragment)] | [Dot, R, Opt(Fragment), Stamp, Value, [Seen+]]   ; the second: a value removal, §5.5
Seen     := [Dot, n]                     ; the dots of Dot's source with counters in [ctr, ctr + n), n ≥ 1
Map      := [7, R, W, [Entry*]]
Entry    := [Dot, Ci, R, Value, Opt(Fragment)] | [Dot, R, Value, Opt(Fragment)] | [Dot, R, []]   ; keyed record (Value is the key), with or without its creation's commit | keyless record, §5.6
Seq      := [8|9, R, W, [Run*]]
Run      := [Dot, n, Creation, Content, [PosW*], [FlagW*]]   ; 1 ≤ n ≤ MAX_RUN
Creation := [] | [Anchor, [[Ci, k]*]]    ; segments: k consecutive elements created by commit Ci; sum of k = n
Content  := string | [Fragment*] | []    ; text | list | none
PosW     := [i, Stamp, Anchor] | [i, Stamp, Anchor, Stamp]   ; 0 ≤ i < n; the fourth: a sibling key (§5.7)
FlagW    := [i_from, i_to, Stamp, bool] | [i_from, i_to, Stamp, false, string]   ; 0 ≤ i_from ≤ i_to < n; the string: an undelete's chars (text)
```
- **Commits** lists every commit other than this one whose stamps the fragment holds, as `(ts, source)`.
  - `Src` 0 entries are the writer's own earlier commits.
  - Entries ascend by `Src`, then by ts.
  - `dwall` is the difference of `wall_ms` to the previous entry of the same `Src`, and absolute for its first.
  - `logical` is the low 16 bits of ts.
  - `base` is the least counter among that commit's stamps in this delta, creations named by segments and entry `Ci`s included.
  - Index 0 is this commit, `(header ts, own, lo)`.
  - A stamp whose counter is its commit's base is written as the bare index. Every commit-level write and the first creation are such stamps.
  - A writer's stamps are all its own, so its table lists only the commits its sibling keys name. Snapshots fill it.
- **Runs.** A run describes elements `e_i` with dots `(first.source, first.ctr + i)`, `0 ≤ i < n`.
  - A run with a `Creation` creates its elements. Segment `[Ci, k]` gives its `k` elements the creation stamp `(ts(Ci), first.source, first.ctr + i)`.
  - `e_0` anchors at `Anchor`, and each later `e_i` at `e_{i-1}`.
  - A run without a `Creation` carries writes on elements created elsewhere.
  - `Content` lists, in order, the content of the elements that **carry content**.
  - In text, an element carries content when it is not deleted (§5.7) once the run's `FlagW` apply. Its content is the creation's char, one Unicode scalar value, and `Content` is one string.
  - In a list, an element carries content when its fragment is non-empty (§4.2) once its `FlagW` apply. Its content is that fragment.
  - A list run is uniform in this (rule 3), so its `Content` has 0 or `n` fragments.
  - `[]` carries none. It is the `Content` of a flag or position delta, or of text creations whose chars the writer dropped under a winning flag (§5.7).
  - A text run carrying no char has `[]`, never `""`.
  - `PosW` are position writes other than the creation.
  - `FlagW` are text flag writes, an undelete's with its chars, and list element resets, `true` only.
- **Creation stamps.** A map entry's creation is a write stamped `(ts, entry dot)`.
  - Its record names the commit by `Ci`, unless it is this commit's own: an own-source dot in `[lo, hi)` with a fragment. So a writer never writes an entry `Ci`, and a snapshot carries the creation ts of every entry it holds whose creation survives.
  - A sequence element's creation ts is its segment's commit's.
  - A set or bag element's creation ts is its value register's stamp, which only its creation writes (§5.5).
- **Keys.** Set elements have no key. Their value is a `Register`.
  - A map record is identified by its dot and its key.
  - A map entry's creation and nested writes each carry the key as their own value.
  - A removal carries the key only in a role-class aspect (spec/data-model.md §9). Elsewhere a removal is the dot's keyless record (§5.6).

### 3.3 Canonical rules
1. **Tables.**
   - `Sources` lists the foreign sources in order of first appearance in the `Fragment`'s canonical encoding, and nothing else.
     - Pages count expanded in place, in link order.
     - List runs count as if not cut by content size (rule 3).
     - Stamps and dots count alike, as encoded.
     - A `Derived` source is preceded by its underlying source.
   - A snapshot's `Sources` then lists each `Session` source its `Frontiers` name that the fragment does not, ascending by bytes.
   - `Commits` holds exactly the commits other than this one with stamps in the fragment, ordered as in §3.2.
   - A `Dot` or `Stamp` takes the bare form whenever it can.
2. **Order.**
   - Elements, entries and runs sort by dot: by source as in §2.2, then by counter.
   - A commit-form delta's own source sorts below every commit ID.
   - Entries of one dot sort keyless first, then by the key's canonical bytes; a link key sorts by its bytes.
   - Each (dot, key) appears at most once.
   - `PosW` sort by `i`, then stamp descending.
   - `FlagW` sort by `(i_from, Stamp)`. Their ranges never overlap and are maximal: adjacent elements with one flag write, both carrying a char or neither, are one range.
   - Segments are in element order, adjacent equal `Ci` merged.
   - Maps sort by canonical key bytes, as every osis map.
3. **Runs** are maximal, up to `MAX_RUN` elements.
   - An element **carries something** when, in text, it is deleted or has a char, and in a list, it has a reset or a non-empty fragment.
   - A creation run extends over consecutive dots of one source while:
     - each element's creation is held;
     - `e_i` was created anchored at `e_{i-1}`;
     - all alike carry something;
     - in a list, all alike have a non-empty fragment or not.
   - A non-creation run extends over consecutive dots with no creation and no position writes, the same flag write or element reset, and the same "carries something" and non-empty fragment.
   - A list run is then cut after each element at which its `Content` fragments since the last cut reach `CHUNK_MAX` bytes, counted as encoded, links included.
   - Each piece after the first is a creation run anchored at the previous element, or a non-creation run.
   - A cut does not restart the `MAX_RUN` count.
4. **Presence and slots.**
   - `W` is encoded whenever the state holds a surviving explicit presence write (§4.3).
   - A position with one slot is that slot, never a `Slots` (§7).
5. **Prune-stable.**
   - A fragment carries no write that another write of the same delta implies or that its prune drops: a delta is prune-stable, as a state is.
   - A snapshot carries no content of deleted elements.
   - A creation and its position write are one write. The position write stays, the creation being held, when `pos`'s top-2 leaves it out (§5.7). In a map, the top-2 is over its dot's records.
   - A reader holds a delta as its pruned form.
6. Own-source counters lie in the header range (§2.3).
7. **Rejected.** A reader rejects a delta as bad input, never a panic, when it breaks a rule of §2.3 or §3.2, or in any case below.
   - **Form**: it is not the canonical encoding of what it decodes to (rules 1–5, spec/data-model.md §5), or holds a `Src`, `Ci` or counter out of range or 0 where 1 is the least.
   - **Runs**:
     - a segment's commit of another source than the run's;
     - a list run whose `Content` reaches `CHUNK_MAX` bytes before its last element;
     - a `FlagW` `false` in a list;
     - a `FlagW` string on a `true` write, or of another length than its range;
     - a run carrying no write: no `Creation`, `Content`, `PosW` or `FlagW`;
     - a text `Content` without a `Creation`;
     - a non-empty `Content` of another length than the run's content-carrying elements;
     - a `PosW` stamped with its element's dot, which is its creation (§2.1), or whose sibling key's ts is not below its stamp's.
   - **Records**:
     - a set, bag or map record carrying no write: no reset, no creation, a fragment absent or empty;
     - a keyless map record carrying a creation or fragment;
     - an entry `Ci` naming this commit, or a commit of another source than the entry's dot;
     - outside a role-class aspect, a keyed record with a reset;
     - a set or bag element whose fragment is not a `Register`, or whose register write has another source than the element's dot.
   - **Value removals**:
     - one in a bag;
     - one whose value is not a reference;
     - `Seen` parts not ascending by first dot and apart: on one source, each starts above the previous one's last counter plus one;
     - a part whose end, `ctr + n`, overflows.
   - **Registers**: a `Register` carrying a reset other than at an aspect root or as a slot of a `Slots`.
   - **`Slots`**:
     - fewer than two slots;
     - a first slot not a register;
     - slot encodings unsorted or repeated;
     - a slot empty or adding nothing to the register's embedding;
     - a slot its pruning (§4.2, §7) would change. What rule 5 leaves out, such as a deleted embedded char, does not count.
   - **`Derived`**:
     - a write stamped with a `Derived` source, other than a text element's creation and that creation as a position write;
     - a position or flag write on an element of `Derived(d)` stamped with dot `d`;
     - a text element created at `(ts, Derived(d), i)` under an effective reset (§4.2) below `(ts, d)`. At a `Slots` position, the effective reset includes its register write's stamp.
   - **Core aspects**, the core schema's (spec/data-model.md §9), at positions its type declares:
     - a fragment other than a `Register` or `Slots` of another encoding than its position's;
     - a register value or map key the typed read refuses (spec/versioning.md §5), and so a link where spec/data-model.md §6 allows none;
     - a case write naming an undeclared case.
   - **Depth**: a fragment that, with every write it carries live, would read deeper than `MAX_VALUE_DEPTH` (spec/data-model.md §5) from the root. Depth counts so:
     - a struct, map or list adds a level, and an enum or set two;
     - a register adds its value's depth;
     - a map key adds its depth below its map, a link counting as a leaf;
     - a `Slots` adds its deepest slot's;
     - pages count in place.
   - **Prune**: a write, or a copy of one, that its prune (§4.2) would drop, a register's reset below its write included (§5.1). The records of one map dot prune each other across pages, so a write in two of them is one copy too many.
   - **Size**: a durable delta whose root fragment or a page counts over `MAX_PAGE_ITEMS` (§8).
   - **Writer's delta**:
     - a `Slots`;
     - a creation run of a `Derived` source;
     - a commit-level write not at the delta stamp;
     - a foreign stamp other than a sibling key;
     - an entry `Ci`;
     - more than `MAX_DELTA_BARE` elements in runs with empty `Content`, pages included.

## 4. Join, prune, presence

### 4.1 Join
`join(A, B)` of one encoding takes the union of the writes, then prunes (§4.2).
- Per register it takes the write of greatest stamp.
- Per reset it takes the greatest stamp.
- Per collection it takes the union of elements by dot. Records of one dot join recursively.
- Different encodings join by §7.
- A state is a fragment with every stamp written in full. Joining a delta into it is the same operation.

**Copy order.** Two copies of one write join part by part, each part to the greater.
- Copies of one write have equal stamps. A valid snapshot's copy joins beside the write's own delta's (spec/validity.md §2), so copies may differ.
- The parts compare so:
  1. the key, in a map dot's records (§5.6): by canonical bytes, the keyless record's copy lowest. A map write's key is its own value;
  2. the value: a register value by canonical bytes, a link by its bytes; a case by its id; a text char by its scalar value;
  3. the rest:
     - a creation or position write by its anchor, `HEAD` lowest, then dot order;
     - then a position write by its sibling key, none lowest;
     - a flag write `true` over `false`. An undelete's char is then taken from the copies of that flag.
- A text char goes with the write carrying it: a creation's with the creation, an undelete's with its flag write (§5.7).
- Creations of one dot under different stamps are one write (§5.7 Join).
- In a `Slots` position, a text slot's embedded records follow the register's winning copy (§7).

### 4.2 Prune
A write with stamp `s` survives iff `s >= E`, its fragment's effective reset.
- Every fragment has an **effective reset** `E = max(E_parent, own R)`. With neither, `E` is `-inf`.
- At equality the write and the reset share a commit, as in a replace or an embedding, and the write wins.
- A register's write is dropped below `E`.
- A composite's presence write (§4.3) is dropped below `E`.
- A composite's children prune under `E`. A nested fragment's own `R` below `E_parent` is dropped like any write.
- A collection element's own `R` survives iff `>= E_parent`. Its content prunes under `max(E_parent, R_elem)`.
- An element left with only its `R` is a **tombstone**.
- **A record with no surviving write goes**, in every collection:
  - a set, bag or map record goes when its content and own `R` are all pruned;
  - a sequence record goes when it has no creation, position, flag or content write.
- What anchors at a gone sequence record sits at its virtual anchor (§6.1).
- **Emptiness**: a fragment is empty iff it holds no surviving write at any depth.
- A `Slots` position has one effective reset, `max(E_parent, greatest slot reset)`. It prunes every slot, a slot's own reset below it included.
- A slot's `W` below another slot's goes (§7).
- A delta pruned against the state it joins may contribute nothing.

### 4.3 Presence
A register is present iff it holds a surviving write, and a composite iff its **presence stamp** survives.
- Composites are bags, structs, enums, sets, maps and sequences.
- The presence stamp is the greatest stamp of the composite's explicit `W` and of every write inside it, but not of its own reset. The writes inside it are:
  - children's writes;
  - element creations, a map entry's being its keyed record's;
  - element resets, value removals and nested resets;
  - case, position and flag writes.
- A sequence creation counts iff it is valued, or its element has a flag write in text or is reset in a list. A text creation is valued when its char is held, and a list creation always is.
- Only explicit `W` is stored. The rest is computed from the surviving writes, so a write going (§4.6, §4.7) can lower presence.
- `W` is a commit-level write. A writer writes it only when creating or replacing a composite with no content writes in the delta, such as an empty set or an empty struct.
- `W` is a write like any other for frontiers and un-merge.
- An aspect is present on a thing iff its root fragment is. `aspects.0` reads the present ones.

### 4.4 Read
A fragment not present reads absent; each encoding's read is in §5.
- In a struct, an absent fragment is a missing field: a reader default or a typed-read error (spec/versioning.md §5).
- In a map entry or list element, it is an element not live.

### 4.5 Ops and net effect
A commit carries the **net effect** of its ops, each resolved against local state when written.
- Resolving an op turns index paths, keys and values into dots.
- So a removal names only dots the writer observed. A reference's removal also names the ranges the writer holds as headers only (§5.5).
- A commit writes one delta per touched aspect. §5 lists each op's writes.
- A register written twice carries the last value.
- All deletions of a commit are one flag write at the delta stamp.
- An element created and removed in one commit is left out once no other write of the commit anchors at it, such as a chained creation or a position write of a moved element. This repeats, so a removed chain goes whole.
- An element created and removed in one commit that is still named stays: a list element with its reset, a text element as its creation without its char.

### 4.6 Un-merge
A node's state of an aspect is the join of every body it holds for it, each without the writes of deltas it judges invalid (spec/validity.md §2) and without gone writes (§4.7).
- The state is a function of the held set, never of the order in which commits, lowerings (spec/validity.md §1) and judgements arrived.
- **Un-merge** is recomputing it.
- **Removed**: exactly the writes of invalid deltas are removed, their record creations included. Writes are attributed by dot (§2.3).
  - Others' writes nested in a record an invalid delta created stay.
  - That record, its creation gone, reads as at a node that never held the delta (§5.6, §5.7 Live).
  - A record left with no write goes (§4.2).
- **A valid snapshot's copies** of those writes stay. A valid snapshot joins whole, so the state holds the snapshot's copy alone, with whatever payload it carries.
- **Seq elements** created by an invalid delta lose their creation: its anchor and char.
  - Others' position and flag writes on them stay, an undelete's char with its flag, and so do writes nested in them.
  - The order is a function of the valid writes: what anchors at an element with no record left sits at its virtual anchor (§6.1).
- A body dropped as covered is held through its valid coverers' copies (spec/history.md §5).
  - Once no valid coverer carries it, it is missing (spec/validity.md §2). Until a copy arrives, the node holds less of it than one that kept it.
- An ephemeral commit un-merged, such as a removed author's (spec/sync-compaction.md §2), goes whole, with its records, as at a node that never held it.

### 4.7 Gone writes
A gone write has no effect on any read.
- **Gone writes**: a delta's writes are **gone** at a node once its wall clock reaches the delta's `expires` (**expiry**, spec/history.md §9), and once it applies a valid purge request naming the delta (spec/history.md §8 Purge).
  - Every write attributed to the delta (§2.3) is gone, resets, flags, position writes and creations included.
  - Ephemeral data is alike.
- The node removes gone writes from every body it holds, the delta's own and each snapshot's copy, and from every copy arriving later, as it removes an invalid delta's (§4.6).
  - What a gone write superseded reads again where a body holding that is held.
  - Others' writes in a record a gone write created read as at a node that never held it.
- Whether a write is gone is judged from the node's clock and the requests it holds, never from what it holds of the body: a node that never held the body reads as one that held and removed it.
- **Value-carrying** writes are register values, case writes, `W`, set and bag element values, map writes and sequence creations.
  - `W` carries an empty composite.
  - A map write carries its record's key.
  - A sequence creation carries the char or the list element.
  - An undelete's char is its flag write's own value.
- Resets, flags and position writes carry no app data.
- Expiry and purge treat both kinds alike. Undo (spec/history.md §14) and a forgotten commit's name (spec/history.md §12 Forgetting) tell them apart.
- What snapshots carry of writes with an end: §8 Values.

### 4.8 Death of a write
Retention dates a replaced body by the deaths of its writes (spec/history.md §1).
- Retention judges when a body was replaced from the bodies a node holds, and never dates it earlier than this section does.
- A write is **dead** at a node once writes lasting at least as long as it supersede it in their join.
  - For a write with no expiry, those are writes with no expiry. For a write with one, they are writes expiring no sooner.
  - A write is superseded when a reset prunes it, a register's implied reset (§5.1) included.
  - A write is superseded when a greater stamp beats it as a register, case, flag or position winner.
  - A write is superseded when its element is deleted or tombstoned, or when it is a set element a value removal hides (§5.5).
  - A gone write is not dead: it is not held.
- **When**: a write dies at the earliest ts among the valid writes the node holds, lasting at least as long, that supersede it.
  - A write that only writes ending sooner supersede has no death: once they end, it reads again.
  - Each superseder is judged against the write alone, so the order of arrival does not matter.
  - A write is held while any held body holds a copy of it. A register write is also held by a copy of its embedding (§7), which supersedes as the write does.
  - A write's ts is its own commit's, also when a snapshot carries it.
  - A valid snapshot's copy of a write whose own delta is invalid counts as the write.
  - A text element's creation dies only by a delete beating the latest undelete of it the node holds. The delete beats it when stamped after it, or as a copy of its stamp: a delete wins the tie (§4.1).
- **Which write**: a write is its position, kind and stamp, never its stamp alone. One op stamps many writes.
  - The positions are a struct field, an enum payload, a set or bag element, a value removal by its dot, a map entry by its dot, each sequence element, and an entry's or element's content below its own writes.
  - A map entry's records are one entry (§5.6). A range record is one position per element.
  - A `Slots` position's slots are one position.
  - A slot's embedding of the register is the register's writes (§7).
- A fragment's **winning writes** are those it holds, except:
  - of a sequence element's position writes, `prev`, and `cur` where it is the creation's own (it wins as the creation);
  - a text flag write that is not the winning one (§5.7);
  - a text creation while its winning flag is a delete;
  - in a map dot's records, a write beaten at its position by one in another record of the dot.
- An embedded char's creation, with its position write, is the register write it copies (§7), whatever records or slots hold it, and dies only with it.
- A write of fragment `A` is dead in `A ⊔ B` iff it wins in `A` and not in `A ⊔ B`.
- **Copies** of one write (§4.1) are one write. What copy order decides never makes a copy another write, so losing by copy order is no death.
- Which elements a value removal hides is read in the copies held as they join, whether or not a reset prunes the element's write or the removal in the state.
- A register write is also the reset its stamp implies (§5.1). So a reset of that stamp at its position, another encoding's, is no death while the write wins.
- **Revival**: only un-merge and gone writes revive a dead write.
  - Invalid and gone writes supersede nothing, so a write only they superseded has no death.
  - A valid write un-merged with the record it sits in still dies at a valid superseder, such as a reset on that record.
- **Hidden writes**: a write hidden in an element not live (§5.6, §5.7 Live), or in a payload of a case not current, is not dead by that.
  - It dies when a reset prunes it or a delete beats a text undelete, a compacting writer's sweep included (spec/sync-compaction.md §1).

## 5. Encodings
Each encoding gives its state, its join beyond §4.1, its read, its ops and its tombstones.
- In op deltas, `D` is the delta stamp, bare `0` on the wire.
- `k, k+1, …` are fresh counters (§2.3).

### 5.1 Register (0)
- State: `R` and an optional write `(stamp, value)`.
- Only an aspect root and the register slot of a `Slots` (§7) carry an `R`. Nested registers, such as struct fields, payload leaves and set element values, have `[]`.
- A write implies a reset at its own stamp (§7), so an `R` below the write is dropped.
- Join: the greater stamp wins.
- Read: the value.
- No tombstones: the reset is the whole removed state.
- Ops:
  - `set v` → `[0, [], 0, v]`;
  - `remove_aspect` at the root → `[0, [D]]`, whatever the state holds;
  - `replace v` at the root → `[0, [D], D, v]`.

### 5.2 Bags: counter (1), max (2), min (3)
- State and join as a set (§5.5). Each element's register holds a contribution.
- Read, bit-identical on every node:
  - counter: the sum of live contributions.
    - Ints sum exactly, clamped to i64, never a panic.
    - Floats sum as f64 in dot order from +0.0.
    - A bag holding both, which only §7 makes, reads as the float sum plus the int sum converted to f64.
  - max, min: the extreme.
    - An int compares against an int by value. Anything with a float compares by IEEE 754 totalOrder on f64: -0.0 < 0.0, the canonical NaN greatest.
    - The fold runs in dot order and replaces only when strictly greater (less), so the lowest dot wins among equals.
  - A contribution that is not an int or float, which only §7 makes, reads as nothing.
  - With no live contribution, a bag reads absent if the presence stamp does not survive. Else counter reads 0, and max and min read absent.
- Ops:
  - `inc(a)`, for max and min "observe a" → one element `[k, [], [[0, [], D, a]]]`;
  - `set v` → reset `D` and one element.
- Tombstones as a set's.
- Non-extreme max and min elements are never dropped, and contributions never folded.

### 5.3 Struct (4)
- State: `R`, `W`, `{field_id: fragment}` by the schema's field IDs.
- Unknown field IDs are kept and joined like any other.
- Join: per field.
- Read: a struct of every present field. Missing fields follow spec/versioning.md §5.
- An unknown field reads as data (`Value`), and typed reads ignore it.
- Ops:
  - `set_field(id, v)` → `[4, [], [], {id: diff of v against the field (§9)}]`;
  - `replace` → `[4, [D], [], {each field's fragment}]`, or with no fields `[4, [D], [D], {}]`.
- No tombstones beyond `R`.

### 5.4 Enum (5)
- State: `R`, `W`, the case register `(stamp, case_id)` and payloads `{case_id: fragment}`.
- A payload write is filed under the case it was made for, and shows only while that case is current.
- A case write stamped between the enum's reset and a payload write shows that write.
- Join: the case register by stamp, payloads per case.
- A case change is a reset, so it prunes every older payload write of every case.
- Read: `[case_id]` or `[case_id, read(payload)]`. It is absent if the case register is, whatever payloads exist.
- A case with a payload type and no payload present is a missing-payload typed-read error, never a panic.
- Ops:
  - `set_case(id, payload)` to another case → `[5, [D], [], [[D, id]], {id: payload}]`;
  - the same case with a changed payload → `[5, [], [], [], {id: diff}]`;
  - `none` of `option<T>` → `[5, [D], [], [[D, 0]], {}]`.
- A path op into the payload of a case that is not current is refused.

### 5.5 Set (6)
- State: `R`, `W`, elements `{dot: (R_elem, value register, removal)}`.
- The value register is written only by the element's creation (§3.2 Creation stamps).
- A **value removal** `(stamp, v, parts)` is a write of its own naming a reference `v` (spec/data-model.md §8) and counter ranges of sources (`Seen`).
- A writer puts a value removal on a fresh dot holding nothing else, at `D`.
- Join: union by dot. Per element, `R` max, register by stamp, and removal max by `(stamp, v, parts)`: `v` by bytes, parts as the sequence of their `(first dot, end)`.
- A removal below `E_parent` is pruned.
- **Live**: an element whose register is present under `E_elem` and that no value removal hides.
- A removal hides an element whose value is its `v`, whose dot lies in one of its parts and whose register write is stamped below it.
- A hidden element stays in the state. Its write is dead (§4.8).
- Read: the distinct values of live elements.
  - A large value compares by keyed content hash (spec/data-model.md §6).
  - Of equal links, the read shows the lowest live element's.
- Ops:
  - `add v` → nothing if an element of value `v` is live, else `[6, [], [], [[k, [], [[0, [], D, v]]]]]`.
  - `remove v` → a record `[dot, [D], []]` for every live element of value `v`.
  - For a reference `v`, `remove v` also writes a value removal `[k, [], [], 0, v, [Seen+]]` naming the counter range of each part of the aspect the writer holds as a header only. Such a part is valid at the writer, its body not received, and not stamped below a held reset of the aspect root.
  - A removal of any other value covers only elements held.
  - `replace {v…}` → reset `D`, then adds.
- **Tombstone lifetime**: until the set is reset. Until then a tombstone drops a late older add, and a removal hides one in its parts.
- Nothing else drops a tombstone.

### 5.6 Map (7)
- State: `R`, `W`, entry records `{(dot, key): (R_rec, creation, fragment)}`, and locally an index from key to live records, which is not in the lattice.
  - A record's key is part of its identity. Each write in it carries the key as its own value (§4.7).
  - A dot's **keyless** record `(dot, -)` holds its removals outside role-class aspects, and nothing else.
  - The records of a dot are one entry (§4.8).
- **Removal** of a record resets every record of its dot.
  - In a role-class aspect, where keys are public ids (spec/data-model.md §9), it is the keyed `(dot, k, R)`.
  - Elsewhere it is `(dot, -, R)`, so a key never outlives its entry's content.
- Join: union by `(dot, key)`. Per record, `R` max, creation by stamp and fragments joined. Then prune:
  - every record of a dot prunes under `E_rec = max(E_parent, every R_rec of the dot)`;
  - each write of the join of the dot's records sits in exactly one record: the one carrying the greatest key among its copies, keyless lowest, as the join of its copies by copy order (§4.1). These writes are the dot's greatest `R_rec` and creation, and what the join of the records' pruned fragments holds;
  - here a nested entry is its dot whatever its records' keys, and a slot's embedding is its register's write (§7);
  - the creation `(ts, dot)` is a write of its own, pruned under `E_rec`;
  - a record holding only the creation, its content un-merged (§4.6), stays, as `[Dot, Ci, R, key, []]`;
  - a record left with only its `R_rec` is a tombstone, and one with no write goes.
- **Live**: a keyed record whose dot's creation is held in it, unpruned, and whose content is present (§4.3).
  - A removal prunes the creation, so a nested write newer than the removal stays hidden until a reset prunes it.
  - Only a new entry shows the key again.
- Read: per key with a live record, the read of the join of its live records. Concurrent puts read as one merged value.
- Of equal links as keys (spec/data-model.md §6), the read shows the lowest live record's, by dot, then key.
- Ops:
  - **Writes into a key** with live records go against the key's read, each into the records it touches:
    - a write into or onto an element of a collection, the outermost such below the key, goes into every live record of the key holding a write of that element, or into every live record if none does, as a creation;
    - such elements are a list or text element, a set or bag element, and a map entry by its dot;
    - any other write, such as a register value, a case write, a reset or `W`, goes into every live record;
    - so a removal of one record takes no other write.
  - `put(key, v)`: with a live entry, `v` by diff (§9) into the key; else a creation `[k, [], key, [fragment of v]]`.
  - `remove(key)`: `D` on every live record of the key, `[dot, [D], key, []]` in a role-class aspect, else `[dot, [D], []]`.
  - Path ops into an entry write into the key.
  - With no live entry, a path op whose remaining path is empty or starts with a key creates one, `[k, [], key, [its writes against absent]]`. An op writing nothing creates nothing.
  - With no live entry, a path op starting with a field or case is refused.
  - `replace`: reset `D`, then puts.
  - `put_new(key, v)`: a creation `[k, [], key, [fragment of v]]` whatever is live, carrying `v` whole and resetting nothing.
  - At a register position other than a map key, `put_new` writes the register with no reset, even when equal. At any other position it is refused.
- Tombstones: a tombstone drops an older nested write, and lives until the map is reset. Nothing else drops it.

### 5.7 Sequences: list (8) and text (9)
Text is a sequence of immutable chars, run-compressed; a list element holds a fragment.
- Text removes an element by a **deleted flag**.
- A list removes an element by an **element reset**. A newer nested write then stays hidden, as in a map.

**State** per element, identified by its creation dot:
- `created`: the creation write `(stamp, anchor)`. It is kept while it survives pruning, even when two later moves have pushed it out of `pos`.
- Text content: the char.
  - It is held as the creation's value, and goes with `created`.
  - When the winning flag write is an undelete carrying a char, it is also held as that write's own value, and goes with that write (§4.7).
  - A node may drop the creation's char once it holds a winning flag write.
- List content: a fragment, pruned under `max(E_parent, R_elem)`.
- `pos`: the two greatest position writes `(stamp, anchor, key)`, the creation included: `cur` and `prev`.
- The **sibling key** orders the element among its anchor's children (§6.1). It is the write's own stamp, unless the write carries one.
  - An undo restoring a position carries the restored write's sibling key. A creation never carries one.
- Text `deleted`: a register of bool, absent meaning false, written over ranges (`FlagW`).
  - With the creation it is one register for the char, by stamp, a flag write winning a tie. It holds the creation's char, an undelete's, or none for a delete.
  - The **winning flag write** is one at or above the creation, or any where no creation is held.
  - A flag write below the creation is beaten and held, as `prev` is.
  - A text element is **deleted** iff its winning flag write is a delete.
- List `R_elem`: the greatest element reset, `FlagW true`. It does not prune `created`, which stays placed.

**Live**:
- A list element is live iff `created` is held and above `R_elem` and its content is present (§4.3). Else it is **deleted**.
- A text element is live iff `created` is held and either no flag write wins and the creation's char is held, or the winning flag write is an undelete carrying its char. It shows that char.
- An undelete without its char hides the element as a delete does.
- An undelete newer than a reset that pruned the creation revives the flag, not the content.

**Join**: union by dot, then prune.
- `created`: one per dot, so creations of one dot under different stamps are one write. The greater stamp wins whole, anchor and char, and the lesser is dropped, also as a position write. Between equal stamps, copy order decides (§4.1).
- `pos`: top-2 by stamp of the position writes and the surviving creation. Copies join by copy order.
- `deleted`: max stamp, then `true` over `false`, then a char over none, then the greater char.
- `R_elem`: max.
- List fragments: join.
- An undelete's char is never folded into the creation's.
- A char without a creation joins as none.

**Read**: the linearization (§6) of the live elements, as their content: in text one string, in a list each fragment's read.

**Ops** are resolved against local state; index paths never go on the wire.
- `insert(after: index|HEAD, items)`: one creation run `[k, n, [anchor, [[0, n]]], content, [], []]`, or several by rule 3.
  - The anchor is the element visually at `index`, `HEAD` for 0.
  - The elements take dots `k…k+n-1`.
- `delete(range)`: a record `[first, m, [], [], [], [[0, m-1, D, true]]]` per maximal run of consecutive dots, all at the one delta stamp.
  - In a list, the element reset prunes their content below `D`.
- `undelete(dots)`, text only: the same with `false`, each element's char in the `FlagW` string.
  - The chars come from the state before the undone delete, or from a clipboard.
  - An element whose char the writer lacks cannot be shown again.
  - A list element is restored by inserting its value again.
- The **range** of a delete or move is the slice of the placement order (§6.1), deleted elements included, from the first to the last visible element selected.
  - So deleted and content-less elements inside it travel with it, and trailing deleted ones stay behind.
  - A move's range leaves out each element holding no position write. Such an element stays on `END` (§6.2).
- `move(range, after: index|HEAD)`:
  - `roots` are the range's elements whose chosen parent (§6.2) is outside it, in visual order;
  - `pred` is the visible element before the range, or `HEAD`;
  - `outside` are the elements outside the range whose chosen parent is inside it, in visual order.
  - It writes, each write taking a counter: each `outside` element, in reverse visual order, to `pred`; root 1 to the destination; root j > 1 to the last element, in placement order, of root j-1's moved subtree.
  - A root's moved subtree is its subtree less the `outside` subtrees.
  - Interior elements are not written.
- `paste(dots, after: index|HEAD)`, text only, restores the elements a cut deleted, `dots` in read order.
  - It applies only where each dot is an element holding its creation and char, they lie in placement order in that order, and no visible element but them lies between the first and the last.
  - It is then a `move` of that slice, `pred` being the visible element before it, followed by `undelete(dots)`.
  - Otherwise it fails: the clipboard no longer matches, and the writer inserts the text instead.
- A path op into element i → `[dot, 1, [], [nested fragment], [], []]`.
- `replace(items)`: reset `D`, then a creation run.
- `remove_aspect`: reset `D` alone. The aspect reads absent.
- A delete or move whose delta would hold more than `MAX_DELTA_BARE` content-less elements (§3.3 rule 7) is refused whole. A delete counts one per element, a move one per written position.
- `replace` and `remove_aspect` clear any length with one reset.

**Tombstones**: a deleted element keeps its record (dot, `pos`, flag or element reset) until a reset prunes its writes.

## 6. Linearization
The order of a sequence is a deterministic function of state.

### 6.1 Tree and order
- Each element has an **anchor**: `HEAD` or another element's dot.
- The children of X are the elements whose chosen position write (§6.2) anchors at X.
- Children order by that write's sibling key, **greatest first**. Equal keys, copies of one write on two elements, order by dot ascending.
- The **placement order** is the depth-first traversal from HEAD: X, then each child's subtree in order.
- Deleted and content-less elements are traversed, their children placed, but not read.
- An anchor naming a dot with no element record in the state is a **virtual anchor** until a record of the dot is held.
  - A virtual anchor is a node of that dot with no position write, so on `END` (§6.2). The elements anchored at it are its children.
  - So these place alike: a creation not yet arrived, one of an invalid delta or of an ephemeral commit gone, a record whose writes were all pruned or gone, and an embedded record gone with its register write, its dot known from `Sources`.

### 6.2 Cycles
1. Every element starts on candidate `cur`; then `prev` (if any), then `END`.
2. While the anchor graph over elements and virtual anchors has a cycle, the cycle's element whose current edge has the least stamp moves to its next candidate. An edge's stamp is its write's stamp, not its sibling key; ties go to the lowest dot.
3. An element on `END` anchors at HEAD below every real stamp, so it comes after every real top-level subtree, with its subtree. `END` elements order by dot ascending. Virtual anchors are on `END` from the start.

The result does not depend on which cycle is found first. An incremental implementation gives the same.

## 7. Encoding slots
A position that sees several encodings holds a **`Slots`**: an optional **register slot** and one slot per non-register encoding seen.
- A position sees several encodings when, for example, an aspect is upgraded from `string` to `text` (spec/versioning.md §4), or two schemas claim one AK (spec/versioning.md §3).
- Slots join pointwise: one encoding by §4.1, and a slot on one side only is taken.
- Writers never write `Slots`: a delta has one encoding at each position, and join forms the slots.

**Embedding.** After a join each non-register slot `X` is `X ⊔ embed(Reg)`, where `embed` of the register slot `{R: r, write (s, v)}` is:
| target | embed |
|---|---|
| counter, max, min | reset `max(r, s)`; one contribution with dot `s.dot`, its register holding `(s, v)` |
| text | reset `max(r, s)`; if `v` is a string, its i-th char an element of dot `(Derived(s.dot), i+1)`, stamped `(s.ts, Derived(s.dot), i+1)`, chained from HEAD |
| struct, enum, set, map, list | reset `max(r, s)` |

A register with no write embeds as reset `r`. There are no other edges.
- **The embedding is the register's**: what it puts into a slot is the register write and reset, not the slot's own.
  - A slot's writes at the stamps the embedding of `s` uses are copies of `s`. These are a text slot's creations at `(s.ts, Derived(s.dot), i)` with their position writes and chars, and a bag's contribution at `s`.
  - Those copies are exactly the embedding of the register's winning copy of `s` (§4.1): a join replaces any others. Other writes on those records stay, and a record left with none goes.
  - A write on such a record under another stamp is a write of its own (§5.7 Join).
  - Wherever writes are told apart, the embedding goes with the register write: in a map dot's records (§5.6), and in un-merge and expiry by dot (§4.6, §4.7).
- Wherever a fragment holds a copy of an embedded char of `s`, the reset `s` implies is over it (§3.3 rule 7).
- **One reset**: the position's effective reset is the greatest among its slots' and its parent's, and prunes every slot (§4.2).
  - So a `replace` or `remove_aspect` in any encoding removes everything older there.
  - A register write resets everything older in every slot and, where an edge exists, embeds its content.
- **One presence write**: a slot's `W` below another slot's is beaten (§4.8) and pruned, as two `W` of one encoding join to the greater.
- **Read**: the **chosen** slot's read. The chosen slot is the one with the greatest stamp anywhere inside it, resets included, ties going to the greater encoding id.
  - The position is present iff the chosen slot is.
  - Ops (§4.5, §9) read the position and write into the slot of their schema's encoding.
  - A slot not held is the register's embedding, or empty with no register slot, and the write creates it.
- **Canonical form**: a slot is dropped when empty or adding nothing to the embedding: `m ⊔ embed(Reg) = embed(Reg)`.
  - One slot left is the position itself.
  - So the slots are a function of the surviving writes.
- `Derived` dots reach the wire through `Sources` when a writer's text insert anchors at an embedded char, and in snapshots.

## 8. Paging and snapshots
Deltas, states and snapshots share one grammar, so any element array, field map or root table may be replaced by links to **pages**.
- **Grammar**: these may be `[Link+]`, LINK-tagged values (spec/data-model.md §5):
  - in `Bag`, `Set`, `Map` and `Seq`, the element array;
  - in `Struct` and `Enum`, the field or payload map, each field one element;
  - each root table, `Sources`, `Commits`, `Frontiers`, `Absorbed` and `Facts`, each entry one element.
- `Src` and `Ci` index tables with pages expanded in link order.
- A page blob is a non-empty array of elements, a non-empty map of consecutive fields, or a link page `[Link+]`.
- Links lead through as many link-page levels as needed, every leaf page at one depth (spec/wire.md §6).
- **When**: a fragment is paged iff its element array or field map, for a table its entries, would exceed `PAGE_TARGET`.
  - The size is of plain CBOR with its elements inline and nested positions as written, so paging is decided bottom-up.
  - Paging is required above and forbidden below `PAGE_TARGET`.
  - A relay-only commit's deltas (spec/commits.md §2) are never paged. Each is bounded by its blob.
- **Boundaries**: pages split at content-defined boundaries over consecutive elements' canonical bytes, by the value chunker (spec/data-model.md §6; exact rule: spec/wire.md §6).
  - A page holds whole elements, so one element over `CHUNK_MAX` is a page alone.
- **Blobs**: pages are blobs under random keys, as chunks are (spec/data-model.md §6).
  - A delta links each blob at most once, so equal pages are separate blobs.
  - A reader rejects a delta linking one twice.
- **Items**: a delta's `Fragment` and each of its pages and link pages count at most `MAX_PAGE_ITEMS` items.
  - Each CBOR head is one item: of an integer, string, array, map, tag, `true`, `false` or float. A tag and its content count apart, and a map's keys and values count each.
  - Each byte of a text string's content is one more item.
  - A reader counts items from the heads before decoding the blob, and rejects a delta above the limit.
- **Join**: a reader fetches every page before applying its commit (spec/commits.md §4).
  - Every page's elements are keyed by dot, so pages are joined independently, streaming.

**Snapshot deltas** stand for an aspect's state (spec/history.md §5 Covered).
- They have the `Snapshot` form (§3.2): `Frontiers := [[Src, ctr]*]`, `Absorbed := [[bytes(32), tid]*]`, `Facts := [Fact*]`, `Fact := by | [by, tid]`.
- **Sources** holds the sources that occur in the fragment, and the own source of each session-form commit with a delta on the aspect that the writer holds.
  - A source occurs in the fragment when a stamp, an element or entry dot, an anchor or a sibling key names it, tombstones included (§3.3 rule 1).
  - The writer holds such a commit when it holds its header, however much of the body and however judged.
- **Frontiers** holds one entry per `Session` source of `Sources`, in table order. `Commit` sources have none.
  - `ctr` ≥ 0 is the greatest counter up to which the writer has applied all that source's writes in this aspect. The fragment reflects every write in those ranges.
  - Applied writes, here, include those a held valid snapshot's frontier reaches, and those below a held valid delta of the source resetting the aspect root or writing it as a register. The fragment reflects them.
  - A parked commit (§2.2) is not applied.
  - A delta its commit was applied without (spec/commits.md §4) is not applied until it joins, unless it has an expiry.
  - A delta whose writes are gone at the writer is applied (Values).
- **Absorbed** lists every commit-form commit whose writes in this aspect the writer has applied, as for `ctr`, and whose source occurs in the fragment or that the writer holds with a delta on the aspect.
  - Each entry is the commit ID, then its author's 15-byte tid. Entries are sorted by ID.
  - It lists no commit writing a live map record the fragment leaves out, as a `secrets.0` snapshot may (spec/keys.md §9 Established and current).
- **Absence**: a commit the tables do not name left no write in the fragment, and is no commit the writer held with a delta on the aspect.
  - A reader takes a commit's absence for that, never for "not received".
  - A `Frontiers` entry of 0 says the writer applied none of the source's writes contiguously.
- **Facts** holds one entry per `Commits` entry, in table order: what a purge judges that commit's writes by where its header is not held (spec/history.md §8 Purge).
  - `by` is the commit's purge-by class on this aspect: 1, 2 or 3 (spec/wire.md §1).
  - The entry adds the commit's purge author (spec/history.md §2) where that is not its author.
  - The author is a session's tid, or the tid a commit-form commit's `Absorbed` entry names.
  - A writer states the facts from the commit's header, else as a held valid snapshot carrying its writes states them.
  - A reader judges a commit by its origin source's entry. A `Derived` source states nothing.
- Bad input:
  - a `Frontiers` entry missing, repeated, out of order or naming a source of another kind;
  - a stamp whose ts is above the snapshot's own;
  - a `Facts` class other than 1, 2 or 3;
  - a `Facts` purge author equal to the author.
- Frontiers and `Absorbed` are no receipts (spec/validity.md §1): they serve covering (spec/history.md §5).
- **Values**: a snapshot's copy of a value never outlives the value.
  - A snapshot without an expiry carries its writer's state as it reads once every write with an end has ended. That is the join of the bodies the writer holds, each without:
    - the writes of a delta with an expiry, expired or not;
    - the writes it holds only from expiring snapshots. A write whose delta's header it holds is judged by that delta, and one a lasting body carries lasts;
    - the writes gone at it (§4.7).
  - So such a snapshot carries every write that only those superseded.
  - It covers no delta with an expiry holding a write live (spec/history.md §5). A node holding it but not such a delta reads as without the delta, like any partial receipt.
  - It carries the live content of every other delta, whatever its purge-by.
  - An **expiring snapshot** is a compaction snapshot whose commit has `expires: T` (spec/history.md §9).
  - Its fragment draws on the writer's state as it reads just before T: the join of its bodies, each without the writes ending before T.
  - For a cover (spec/history.md §4 Purge on replace), the fragment is that state whole.
  - Otherwise it is only the writes the writer holds from valid bodies ending at T. A delta expiring at T gives its writes. An expiring snapshot ending at T gives its copies of writes held only from expiring snapshots, none ending later.
  - Every `Frontiers` entry of an expiring snapshot is 0, and its `Absorbed` is empty.
  - So a node holding a writer's lasting snapshot and its expiring snapshots of one moment reads at every time what that writer's state reads then, but for later writes. Who writes an expiring snapshot: spec/keys.md §17 Granted without history.
  - At T every node drops an expiring snapshot's body whole, read or not. A copy arriving later joins nothing.

## 9. Structural diff
A diff of a local fragment `S` to a new value `v` is a delta with `read(join(S, diff(S, v))) == v`; its edit script is not normative beyond the rules below.
- `S` may be absent.
- The diff reads through the writer's **view**: a projection of read values onto what its schema can type, the identity for untyped writes.
- **Identity**: an element the script keeps or edits keeps its dot, so concurrent writes into it survive. Only elements it deletes lose theirs.
- Equality compares `view(read(...))` with `v`'s side.
- An element or entry whose view fails, such as by an unknown enum case or a type mismatch, is **opaque**: never matched, removed or inserted again, and left where it is (spec/versioning.md §5).
- A struct field present in `S` but not in `v` is left alone.
- A field absent in `S` whose value in `v` is its declared default gets no write.
- A replace ignores `S`: a reset, then the diff against absent.
- `S` is compared as it reads now.
  - A gone write reads absent, so its position is written again.
  - A value still carried is matched and keeps its expiry, going at its T though the new delta lives longer.
