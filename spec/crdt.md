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

## 1. Model
- An **aspect state** is a tree of **fragments**, each of one merge **encoding** (§3.1) that fixes its state, join and read.
- A **position** holds one fragment: an aspect root, a struct field, an enum payload, a map entry's value or a list element's content.
- A **write** is the smallest unit of authorship: a register value, an element creation, a reset, or a flag, case, position or presence write. Each carries a **stamp** (§2.2). A write is never changed, only beaten by a later stamp or pruned by a reset.
- A **reset** is a stamp on a fragment or element. It prunes every write under it with a smaller stamp (§4.2), and nothing else removes anything:
  - at a register, struct field or aspect root, a write at or above the reset shows;
  - a map entry or list element is **live** only while its creation is held and no reset reaches it (§5.6, §5.7). A newer write into one that is not live stays in the state, hidden, until a reset prunes it;
  - an enum payload shows only while its case is current (§5.4).
- A **delta** is a fragment of the same grammar as a state. Applying it is join (§4.1).
- **Read** is a deterministic function from state to an osis value (spec/data-model.md §4). Apps see only reads.

Notation: maps `{k: v}` in this file have int keys, sorted. The **writer** is the node producing a delta, a **reader** any node joining it.

## 2. Stamps

### 2.1 Sources and dots
A **dot** `(source, counter)`, counter ≥ 1, identifies one write for good, and the element that write creates. Its **source** is one of:
- `Commit(id)`: the commit itself, by its 32-byte ID. Counters run from 1 across all its deltas, each aspect a disjoint range.
- `Session(tid, nonce)`: a session of the author `tid` (spec/commits.md §1) under a random 16-byte nonce. Counters are per (aspect, session), contiguous from 1 and never reused.
  - A node begins a new session at every start, under a fresh nonce, so two copies of one store never share one. It begins another once a session-form write of the current one turns invalid.
  - All its session-form writes, durable or ephemeral, use the current session, but ephemeral writes with an expiry use a second one, begun with it. An ephemeral commit holding writes with and without an expiry is in commit form.
- `Derived(dot)`: a synthetic source for the several identities the register embedding makes of one register write `dot` (§7). No writer writes it. Its counters start at 1.

A commit writes in one form, commit or session, marked in its header (spec/commits.md §3).

### 2.2 Timestamps and stamps
- A **timestamp** `ts` is one integer `wall_ms * 2^16 + logical`, `wall_ms < 2^47`.
- **Clock**: a node's clock is `max(own wall clock, last ts seen)` (spec/sync-streams.md §1); `logical` counts up within one `wall_ms`. Receiving a commit advances it to the commit's ts.
- **Ahead of the clock**: a received commit with `wall_ms(ts)` more than `MAX_DRIFT` ahead of the receiver's wall clock is pending (spec/commits.md §4) until the clock catches up. One the node makes itself never is, whoever signs it.
- A **stamp** is `(ts, dot)`. Every write of a commit has the commit's ts.
- **Total order on stamps**: by ts, then dot. "Later", "greater" and "wins" mean this order everywhere.
  - Dots order by source kind (`Session` < `Commit`), then source bytes (tid and nonce; commit ID), then counter.
  - `(Derived(d), i)` orders as the sequence `(d.source, d.ctr, i)` against any other dot's `(source, ctr)`: right after `d`, below every other greater write.
  - Two different writes never compare equal, except commit-level writes sharing a delta stamp (§2.3) and one write's copies in several records of a map dot (§5.6).
- **Next stamp**: a node's next commit stamps above every stamp it holds, except the ephemeral commit that follows a durable one under its ts (spec/sync-compaction.md §2).

### 2.3 Counters and attribution
A delta's writes take counters from the range `[lo, hi)` of its source, its header's (spec/commits.md §1).
- **Commit-level writes** are register values, fragment and element resets, flag writes, case writes and presence writes. All have the **delta stamp** `(ts, source, lo)`. A delta holds at most one per register. Against the delta's own reset they win by `>=` (§4.2).
- **Creations and position writes** are sequence, set and map element creations, bag contributions and position writes (§6.1). Each takes its own counter, the next in op order from `lo`. The first creation shares `lo` with the delta stamp; the two meet only as a text element's char register, where a flag write wins the tie (§5.7).
- `hi = max(lo + 1, last counter + 1)`: every delta takes at least one counter.
- A reader checks that every own-source write lies in `[lo, hi)`, that every commit-level write has the delta stamp, and that every own-source dot used as an element identity or anchor is in `[lo, hi)`, created here, or below `lo`. A counter repeated is not rejected for that: it joins by copy order (§4.1). One write in several records of a map dot is (§3.3 rule 7 Prune).
- **Attribution**: a write belongs to the delta whose range holds its dot, and to that commit's author; an element's or entry's creation is its dot's. In commit form that delta is the commit's delta on the aspect. A `Derived` dot's write belongs to its underlying dot's delta.

### 2.4 What merge reads from the header
Merge reads only these header fields:
- the commit's ts;
- per delta, `(tid, ak, [lo, hi), delta hash)` and its `expires` (§4.7), one delta per (tid, ak);
- the dot form: commit, or session with its nonce;
- the snapshot mark (§8): a snapshot carries only foreign writes and takes no counters.

## 3. Wire grammar
Deltas and snapshots are osis canonical CBOR (spec/data-model.md §5). A **delta** is `[nonce, Sources, Commits, Fragment]`, a 16-byte random nonce first; its hash covers the whole array.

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

- An unknown encoding id at any depth parks the whole delta (spec/versioning.md §2).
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
- **Commits** lists every commit other than this one whose stamps the fragment holds, as `(ts, source)`, ascending by `Src`, then by ts. `Src` 0 entries are the writer's own earlier commits.
  - `dwall` is the difference of `wall_ms` to the previous entry of the same `Src`, and absolute for its first. `logical` is the low 16 bits of ts.
  - `base` is the least counter among that commit's stamps in this delta, creations named by segments and entry `Ci`s included. A stamp whose counter is its commit's base is written as the bare index.
  - Index 0 is this commit, `(header ts, own, lo)`; every commit-level write and the first creation are stamped so.
  - A writer's stamps are all its own, so only commits its sibling keys name (§5.7) are in its table. A snapshot's names every commit it carries writes of.
- **Runs.** A run describes elements `e_i` with dots `(first.source, first.ctr + i)`, `0 ≤ i < n`.
  - A run with a `Creation` creates its elements: segment `[Ci, k]` gives its `k` elements the creation stamp `(ts(Ci), first.source, first.ctr + i)`. `e_0` anchors at `Anchor`, each later `e_i` at `e_{i-1}`.
  - A run without one carries writes on elements created elsewhere.
  - `Content` lists, in order, the content of the elements that **carry content** once the run's `FlagW` apply, `[]` where none does. In text these are the elements the run creates that are not deleted (§5.7), with their creation's char, one Unicode scalar value each, as one string; `[]` there also stands for creations whose chars the writer dropped under a winning flag. In a list they are those with a non-empty fragment (§4.2); a list run is uniform in this (§3.3 rule 3), so it has 0 or `n` fragments.
  - `PosW` are position writes other than the creation.
  - `FlagW` are text flag writes, an undelete's with its chars, and list element resets, `true` only.
- **Creation stamps.** A map entry's creation is a write stamped `(ts, entry dot)`. Its record names the commit by `Ci`, unless it is this commit's own: an own-source dot in `[lo, hi)` with a fragment. So a writer never writes an entry `Ci`, and a snapshot carries the creation ts of every entry it holds whose creation survives. A sequence element's creation ts is its segment's commit's. A set or bag element's is its value register's stamp, which only its creation writes (§5.5).
- **Keys.** A map record is identified by its dot and its key. A creation and nested writes sit in records carrying the key; a removal does only in a role aspect (spec/data-model.md §9), and elsewhere is the dot's keyless record (§5.6). A set element has no key: its value is a `Register`.

### 3.3 Canonical rules
1. **Tables.**
   - `Sources` lists the foreign sources in order of first appearance in the `Fragment`'s canonical encoding, stamps and dots alike, and nothing else. Pages count expanded in place, in link order; list runs as if not cut by content size (rule 3). A `Derived` source is preceded by its underlying source.
   - A snapshot's `Sources` then lists each `Session` source its `Frontiers` name that the fragment does not, ascending by bytes.
   - `Commits` holds exactly the commits other than this one with stamps in the fragment.
   - A `Dot` or `Stamp` takes the bare form whenever it can.
2. **Order.**
   - Elements, entries and runs sort by dot: by source as in §2.2, a commit-form delta's own source below every commit ID, then by counter.
   - Entries of one dot sort keyless first, then by the key's canonical bytes, a link key by its bytes. Each (dot, key) appears at most once.
   - `PosW` sort by `i`, then stamp descending.
   - `FlagW` sort by `(i_from, Stamp)`. Their ranges never overlap and are maximal: adjacent elements with one flag write, both carrying a char or neither, are one range.
   - Segments are in element order, adjacent equal `Ci` merged.
   - Maps sort by canonical key bytes, as every osis map.
3. **Runs** are maximal, up to `MAX_RUN` elements. An element **carries something** when, in text, it is deleted or has a char, and in a list, it has a reset or a non-empty fragment.
   - A creation run extends over consecutive dots of one source while each element's creation is held, `e_i` was created anchored at `e_{i-1}`, all alike carry something and, in a list, all alike have a non-empty fragment or not.
   - Another run extends over consecutive dots with no creation and no position writes, the same flag write or element reset, and the same "carries something" and non-empty fragment.
   - A list run is then cut after each element at which its `Content` fragments since the last cut reach `CHUNK_MAX` bytes, counted as encoded, links included. Each later piece of a creation run is one anchored at the previous element. A cut does not restart the `MAX_RUN` count.
4. **Presence and slots.** `W` is encoded whenever the state holds a surviving explicit presence write (§4.3). A position with one slot is that slot, never a `Slots` (§7).
5. **Pruned.** A fragment carries no write that another write of the same delta implies or that its prune drops, and a reader holds a delta as its pruned form.
   - A snapshot carries no content of deleted elements.
   - A creation and its position write are one write, written as the `Creation` alone, also where `pos`'s top-2 leaves that position out (§5.7; in a map, over its dot's records).
6. Own-source counters lie in the header range (§2.3).
7. **Rejected.** A reader rejects a delta as bad input when it breaks a rule of §2.3 or §3.2, or in any case below.
   - **Form**: it is not the canonical encoding of what it decodes to (rules 1–5, spec/data-model.md §5), or holds a `Src`, `Ci` or counter out of range or 0 where 1 is the least.
   - **Runs**:
     - a segment's commit of another source than the run's;
     - a list run whose `Content` reaches `CHUNK_MAX` bytes before its last element;
     - a `FlagW` `false` in a list;
     - a `FlagW` string on a `true` write, or of another length than its range;
     - a run carrying no write: no `Creation`, `Content`, `PosW` or `FlagW`;
     - a text `Content` without a `Creation`, or one that is `""`;
     - a non-empty `Content` of another length than the run's content-carrying elements;
     - a `PosW` stamped with its element's dot, which is its creation (§2.1), or whose sibling key's ts is not below its stamp's.
   - **Records**:
     - a set, bag or map record carrying no write: no reset, no creation, a fragment absent or empty;
     - a keyless map record carrying a creation or fragment;
     - an entry `Ci` naming this commit, or a commit of another source than the entry's dot;
     - outside a role aspect, a keyed record with a reset;
     - a set or bag element whose fragment is not a `Register`, or whose register write has another source than the element's dot.
   - **Value removals** (§5.5):
     - one in a bag, or whose value is not a reference;
     - `Seen` parts not ascending by first dot and apart: on one source, each starts above the previous one's last counter plus one;
     - a part whose end, `ctr + n`, overflows.
   - **Registers**: a `Register` carrying a reset other than at an aspect root or as a slot of a `Slots`.
   - **`Slots`**:
     - fewer than two slots, a first slot not a register, or slot encodings unsorted or repeated;
     - a slot empty or adding nothing to the register's embedding;
     - a slot its pruning (§4.2, §7) would change. What rule 5 leaves out, such as a deleted embedded char, does not count.
   - **`Derived`**:
     - a write stamped with a `Derived` source, other than a text element's creation and that creation as a position write;
     - a position or flag write on an element of `Derived(d)` stamped with dot `d`;
     - a text element created at `(ts, Derived(d), i)` under an effective reset (§4.2) below `(ts, d)`. At a `Slots` position, the effective reset includes its register write's stamp.
   - **Core aspects** (spec/data-model.md §9), at positions their type declares:
     - a fragment other than a `Register` or `Slots` of another encoding than its position's;
     - a register value or map key the typed read refuses (spec/versioning.md §5), and so a link where spec/data-model.md §6 allows none;
     - a case write naming an undeclared case.
   - **Depth**: a fragment that, with every write it carries live, would read deeper than `MAX_VALUE_DEPTH` (spec/data-model.md §5) from the root. A struct, map or list adds a level, an enum or set two; a register its value's depth; a map key its depth below its map, a link counting as a leaf; a `Slots` its deepest slot's; pages count in place.
   - **Prune**: a write, or a copy of one, that its prune (§4.2) would drop, a register's reset below its write included (§5.1). The records of one map dot prune each other across pages, so a write in two of them is one copy too many.
   - **Size**: a durable delta whose root fragment or a page counts over `MAX_PAGE_ITEMS` (§8).
   - **A delta that is no snapshot's**, holding a `Slots`, a creation run of a `Derived` source, a commit-level write not at the delta stamp, a foreign stamp other than a sibling key, or an entry `Ci`.

## 4. Join, prune, presence

### 4.1 Join
`join(A, B)` of one encoding takes the union of the writes, then prunes (§4.2): per register and per reset the write of greatest stamp, per collection the union of its elements by dot, records of one dot joined recursively. Different encodings join by §7. A state is a fragment with every stamp written in full; joining a delta into it is the same operation.

**Copy order.** Two copies of one write have equal stamps but may differ, as a valid snapshot's copy joins beside the write's own delta's (spec/validity.md §2). They join part by part, each part to the greater:
1. the key of the map record holding the copy (§5.6): by canonical bytes, the keyless record's lowest;
2. the value: a register value by canonical bytes, a link by its bytes; a case by its id; a text char by its scalar value;
3. a creation or position write by its anchor, `HEAD` lowest, then dot order; then a position write by its sibling key, none lowest;
4. a flag write `true` over `false`.

A text char goes with the write carrying it: a creation's with the creation, an undelete's with its flag write, taken from the copies of that flag (§5.7). In a `Slots` position, a text slot's embedded records follow the register's winning copy (§7).

### 4.2 Prune
Every fragment has an **effective reset** `E = max(E_parent, own R)`, `-inf` with neither. A write with stamp `s` in it survives iff `s >= E`. At equality the write and the reset share a commit, as in a replace or an embedding, and the write wins.
- This holds for a register's write, a composite's presence write (§4.3) and, under `E` as their parent's, its children; a nested fragment's own `R` below `E_parent` goes like any write.
- A collection element's own `R` survives iff `>= E_parent`. Its content prunes under `max(E_parent, R_elem)`. An element left with only its `R` is a **tombstone**.
- **A record with no surviving write goes**, in every collection. What anchors at a gone sequence record sits at its virtual anchor (§6.1).
- **Empty**: a fragment that holds no surviving write at any depth.
- A `Slots` position has one effective reset, `max(E_parent, greatest slot reset)`. It prunes every slot, a slot's own reset below it included. A slot's `W` below another slot's goes (§7).

### 4.3 Presence
A register is present iff it holds a surviving write. A composite (bag, struct, enum, set, map, sequence) is present iff its **presence stamp** survives: the greatest stamp of its explicit `W` and of every write inside it, but not of its own reset.
- The writes inside it are its children's writes; element creations, a map entry's being its keyed record's; element resets, value removals and nested resets; case, position and flag writes.
- A sequence creation counts iff it is valued (in text, its char is held; in a list, always), or its element has a flag write in text or is reset in a list.
- Only `W` is stored; the rest is computed from the surviving writes, so a write going (§4.6, §4.7) can lower presence. A writer writes `W`, a commit-level write, only when creating or replacing a composite with no content writes in the delta, such as an empty set.
- An aspect is present on a thing iff its root fragment is.

### 4.4 Read
A fragment not present reads absent; each encoding's read is in §5. In a struct, an absent fragment is a missing field (spec/versioning.md §5); in a map entry or list element, it is an element not live.

### 4.5 Ops
A commit carries what its ops come to, each resolved against local state when written, as one delta per touched aspect. §5 lists each op's writes.
- Resolving an op turns index paths, keys and values into dots. So a removal names only what the writer observed: dots and, for a reference, also the ranges it holds as headers only (§5.5).
- A register written twice carries the last value. All deletions of a commit are one flag write at the delta stamp.
- An element created and removed in one commit is left out, unless a write the commit keeps anchors at it: then a list element stays with its reset, a text element as its creation without its char.

### 4.6 Un-merge
A node's state of an aspect is the join of every body it holds for it, each without the writes of deltas it judges invalid (spec/validity.md §2) and without gone writes (§4.7). **Un-merge** is recomputing it.
- **Removed** are exactly the writes of invalid deltas, by attribution (§2.3), their record creations and a sequence element's anchor and char included. Others' writes nested in a record an invalid delta created stay, and so do others' position and flag writes on it: the record then reads as at a node that never held the delta (§5.6, §5.7 Live, §6.1).
- **A valid snapshot joins whole**: its copies of those writes stay, with whatever payload it carries.
- A body dropped as covered is held through its valid coverers' copies (spec/history.md §5). Once no valid coverer carries it, it is missing (spec/validity.md §2), and until a copy arrives the node holds less than one that kept it.
- An ephemeral commit un-merged goes whole, with its records.

### 4.7 Gone writes
A gone write has no effect on any read.
- **Gone writes**: every write attributed to a delta (§2.3), creations, resets, flags and position writes included, is **gone** at a node once its wall clock reaches the delta's `expires` (**expiry**, spec/history.md §9), and once it applies a valid purge request naming the delta (spec/history.md §8 Purge).
- The node removes gone writes from every body it holds, the delta's own and each snapshot's copy, and from every copy arriving later, as it removes an invalid delta's (§4.6). What a gone write superseded reads again where a body holding that is held.
- Whether a write is gone is judged from the node's clock and the requests it holds, never from what it holds of the body.
- **Value-carrying** writes are those that carry app data: register values, case writes, `W` (an empty composite), set and bag element values, map record creations (the key) and sequence creations (the char or list element). An undelete's char is its flag write's own value. Undo (spec/history.md §14) and a forgotten commit's name (spec/history.md §12) go by these; expiry and purge treat all writes alike.

### 4.8 Death of a write
History dates a replaced body by the deaths of its writes (spec/history.md §1), judged from the valid writes a node holds.
- A write is **superseded** when a reset prunes it, a register's implied reset (§5.1) included; when a greater stamp beats it as a register, case, flag or position winner; when its element is deleted or tombstoned; or when a value removal hides it (§5.5).
- A write is **dead** once writes lasting at least as long supersede it: for one with no expiry, writes with none; for one with an expiry, writes expiring no sooner or never. One that only writes ending sooner supersede has no death: once they end, it reads again. A gone write is not dead: it is not held.
- **When**: a write dies at the earliest ts among the held valid writes, lasting at least as long, that supersede it, each judged against the write alone.
  - A write's ts is its own commit's, also when a snapshot carries it.
  - It is held while any held body holds a copy of it, or of its embedding (§7), which supersedes as the write does. A valid snapshot's copy of a write whose own delta is invalid counts as the write.
  - A text element's creation dies only by a delete that beats the latest undelete of it held, being stamped after it or a copy of its stamp (a delete wins the tie, §4.1).
- **Which write**: a write is its position, kind and stamp, never its stamp alone, as one op stamps many writes.
  - Its position is a struct field, an enum payload, a set or bag element, a value removal by its dot, a map entry by its dot (all its records together, §5.6), each sequence element, or an entry's or element's content below its own writes. A `Slots` position's slots are one position.
  - Copies of one write (§4.1) are one write, so losing by copy order is no death. An embedded char's creation, with its position write, is the register write it copies (§7), and dies only with it.
- **Winning writes** of a fragment are all it holds, except:
  - of a sequence element's position writes, `prev`, and `cur` where it is the creation's own (it wins as the creation);
  - a text flag write that is not the winning one, and a text creation while its winning flag is a delete (§5.7);
  - in a map dot's records, a write beaten at its position by one in another record of the dot.

  A write of fragment `A` is dead in `A ⊔ B` iff it wins in `A` and not in `A ⊔ B`.
- Which elements a value removal hides is read in the copies held as they join, whether or not a reset prunes the element's write or the removal.
- A reset stamped as a register write, at its position in another encoding, is the reset that write implies, and no death while the write wins.
- **Revival**: only un-merge and gone writes revive a dead write, as invalid and gone writes supersede nothing. A valid write un-merged with the record it sits in still dies at a valid superseder, such as a reset on that record.
- **Hidden writes**: a write in an element not live (§5.6, §5.7 Live), or in a payload of a case not current, is not dead by that. It dies when a reset prunes it or a delete beats a text undelete, a compacting writer's sweep included (spec/sync-compaction.md §1).

## 5. Encodings
Each encoding gives its state, its join beyond §4.1, its read and its ops. In op deltas, `D` is the delta stamp, bare `0` on the wire; `k, k+1, …` are fresh counters (§2.3). A tombstone lasts until its collection is reset; nothing else drops one.

### 5.1 Register (0)
- State: `R` and an optional write `(stamp, value)`. A write implies a reset at its own stamp (§7), so an `R` below it is dropped.
- Only an aspect root and the register slot of a `Slots` (§7) carry an `R`. Nested registers, such as struct fields, payload leaves and set element values, have `[]`.
- Join: the greater stamp wins. Read: the value.
- Ops:
  - `set v` → `[0, [], 0, v]`;
  - `remove_aspect` at the root → `[0, [D]]`, whatever the state holds;
  - `replace v` at the root → `[0, [D], D, v]`.

### 5.2 Bags: counter (1), max (2), min (3)
- State and join as a set (§5.5), without value removals. Each element's register holds a contribution; none is ever folded or dropped for not being the extreme.
- Read, bit-identical on every node:
  - counter: the sum of live contributions. Ints sum exactly, then clamp to i64. Floats sum as f64 in dot order from +0.0. A bag holding both, which only §7 makes, reads as the float sum plus the int sum converted to f64.
  - max, min: the extreme. An int compares against an int by value; anything with a float by IEEE 754 totalOrder on f64: -0.0 < 0.0, the canonical NaN greatest. The fold runs in dot order and replaces only when strictly greater (less), so the lowest dot wins among equals.
  - A contribution that is not an int or float, which only §7 makes, reads as nothing.
  - With no live contribution, a bag not present reads absent; else counter reads 0, and max and min read absent.
- Ops:
  - `inc(a)`, for max and min "observe a" → one element `[k, [], [[0, [], D, a]]]`;
  - `set v` → reset `D` and one element.

### 5.3 Struct (4)
- State: `R`, `W`, `{field_id: fragment}`. Field IDs the schema does not know are kept and joined like any other.
- Join: per field.
- Read: a struct of every present field. An unknown field reads as data (`Value`), and typed reads ignore it.
- Ops:
  - `set_field(id, v)` → `[4, [], [], {id: diff of v against the field (§9)}]`;
  - `replace` → `[4, [D], [], {each field's fragment}]`, or with no fields `[4, [D], [D], {}]`.

### 5.4 Enum (5)
- State: `R`, `W`, the case register `(stamp, case_id)` and payloads `{case_id: fragment}`. A payload write is filed under the case it was made for, and shows only while that case is current.
- Join: the case register by stamp, payloads per case. A change of case is written with a reset, so it prunes every older payload write of every case.
- Read: `[case_id]` or `[case_id, read(payload)]`, absent if the case register is, whatever payloads exist. A case with a payload type and no payload present is a typed-read error.
- Ops:
  - `set_case(id, payload)` to another case → `[5, [D], [], [[D, id]], {id: payload}]`;
  - the same case with a changed payload → `[5, [], [], [], {id: diff}]`;
  - `none` of `option<T>` → `[5, [D], [], [[D, 0]], {}]`.
- A path op into the payload of a case that is not current is refused.

### 5.5 Set (6)
- State: `R`, `W`, elements `{dot: (R_elem, value register, removal)}`. The value register is written only by the element's creation.
- A **value removal** `(stamp, v, parts)` is a write naming a reference `v` (spec/data-model.md §8) and counter ranges of sources (`Seen`), on a fresh dot holding nothing else, at `D`. It hides an element whose value is `v`, whose dot lies in one of its parts and whose register write is stamped below it. A hidden element stays in the state, its write dead (§4.8). A removal below `E_parent` is pruned.
- Join: union by dot. Per element, `R` max, register by stamp, and removal max by `(stamp, v, parts)`: `v` by bytes, parts as the sequence of their `(first dot, end)`.
- **Live**: an element whose register is present under `E_elem` and that no value removal hides.
- Read: the distinct values of live elements, a large one compared by keyed content hash (spec/data-model.md §6). Of equal links, the read shows the lowest live element's.
- Ops:
  - `add v` → nothing if an element of value `v` is live, else `[6, [], [], [[k, [], [[0, [], D, v]]]]]`.
  - `remove v` → a record `[dot, [D], []]` for every live element of value `v`. For a reference `v`, also a value removal `[k, [], [], 0, v, [Seen+]]` naming the counter range of each part of the aspect the writer holds as a header only: valid at the writer, its body not received, and not stamped below a held reset of the aspect root.
  - `replace {v…}` → reset `D`, then adds.

### 5.6 Map (7)
- State: `R`, `W`, entry records `{(dot, key): (R_rec, creation, fragment)}`. The records of a dot are one entry. Several live entries may share a key, made concurrently; they read as one.
- **Removal** of an entry resets every record of its dot. In a role aspect, where keys are public ids (spec/data-model.md §9), it is the keyed `(dot, k, R)`. Elsewhere it is the dot's **keyless** record `(dot, -, R)`, which holds nothing else, so a key never outlives its entry's content.
- Join: union by `(dot, key)`. Per record, `R` max, creation by stamp and fragments joined. Then prune:
  - every record of a dot prunes under `E_rec = max(E_parent, every R_rec of the dot)`, its creation `(ts, dot)` too, as a write of its own;
  - each write of the join of the dot's records (the greatest `R_rec` and creation, and what the join of the records' pruned fragments holds) sits in exactly one record: the one carrying the greatest key among its copies, keyless lowest, as the join of its copies by copy order (§4.1). Here a nested entry is its dot whatever its records' keys, and a slot's embedding is its register's write (§7);
  - a record holding only the creation, its content un-merged (§4.6), stays, as `[Dot, Ci, R, key, []]`.
- **Live**: a keyed record whose dot's creation is held in it, unpruned, and whose content is present (§4.3).
- Read: per key with a live record, the read of the join of its live records. Of equal links as keys (spec/data-model.md §6), the read shows the lowest live record's, by dot, then key.
- Ops:
  - **Writes into a key** with live records go against the key's read:
    - a write into or onto an element of a collection goes into every live record of the key holding a write of that element, or into every live record if none does, as a creation. The element is the outermost below the key: a list or text element, a set or bag element, or a map entry by its dot;
    - any other write, such as a register value, a case write, a reset or `W`, goes into every live record. So removing one record takes no other's write.
  - `put(key, v)`: with a live entry, `v` by diff (§9) into the key; else a creation `[k, [], key, [fragment of v]]`.
  - `put_new(key, v)`: that creation whatever is live, carrying `v` whole and resetting nothing.
  - `remove(key)`: `D` on every live record of the key, `[dot, [D], key, []]` in a role aspect, else `[dot, [D], []]`.
  - A path op into an entry writes into the key. With no live entry, one whose remaining path is empty or starts with a key creates one, `[k, [], key, [its writes against absent]]`, unless it writes nothing; one starting with a field or case is refused.
  - `replace`: reset `D`, then puts.

### 5.7 Sequences: list (8) and text (9)
Text is a sequence of immutable chars; a list element holds a fragment. Text removes an element by a **deleted flag**, which an undo can clear; a list by an **element reset**, under which a newer nested write stays hidden, as in a map.

**State** per element, identified by its creation dot:
- `created`: the creation write `(stamp, anchor)`, kept while it survives pruning, even when two later moves have pushed it out of `pos`.
- `pos`: the two greatest position writes `(stamp, anchor, key)`, the creation included: `cur` and `prev`. The **sibling key** orders the element among its anchor's children (§6.1). It is the write's own stamp, unless the write carries one: an undo restoring a position carries the restored write's. A creation never carries one.
- Text `deleted`: flag writes over ranges (`FlagW`), one register of bool per element, absent meaning false.
  - The **winning flag write** is the latest, where it is at or above the creation or no creation is held. One below the creation is beaten and held, as `prev` is.
  - A text element is **deleted** iff its winning flag write is a delete.
- Text content: the char, held as the creation's value, and goes with `created`. An undelete carries the char too, as that write's own value, which goes with that write (§4.7) and is never folded into the creation's. A node may drop the creation's char once it holds a winning flag write.
- List `R_elem`: the greatest element reset, `FlagW true`. It does not prune `created`, which stays placed. List content: a fragment, pruned under `max(E_parent, R_elem)`.

A deleted element keeps its record (dot, `pos`, flag or element reset) until a reset prunes its writes.

**Live**:
- A list element is live iff `created` is held and above `R_elem` and its content is present (§4.3). Else it is **deleted**.
- A text element is live iff `created` is held and either no flag write wins and the creation's char is held, or the winning flag write is an undelete carrying its char. It shows that char. An undelete without its char hides the element as a delete does, and one newer than a reset that pruned the creation shows nothing.

**Join**: union by dot, then prune.
- `created`: one per dot, so creations of one dot under different stamps are one write. The greater stamp wins whole, anchor and char, and the lesser is dropped, also as a position write.
- `pos`: top-2 by stamp of the position writes and the surviving creation.
- `deleted`: max stamp, then `true` over `false`, then a char over none, then the greater char.
- `R_elem`: max. List fragments: join.
- A char without a creation joins as none.

**Read**: the linearization (§6) of the live elements, as their content: in text one string, in a list each fragment's read.

**Ops** are resolved against local state; index paths never go on the wire.
- `insert(after: index|HEAD, items)`: one creation run `[k, n, [anchor, [[0, n]]], content, [], []]`, or several by §3.3 rule 3. The anchor is the element visually at `index`, `HEAD` for 0. The elements take dots `k…k+n-1`.
- `delete(range)`: a record `[first, m, [], [], [], [[0, m-1, D, true]]]` per maximal run of consecutive dots. In a list, the element reset prunes their content below `D`.
- `undelete(dots)`, text only: the same with `false`, each element's char, as it was before the undone delete, in the `FlagW` string. An element whose char the writer lacks cannot be shown again. A list element is restored by inserting its value again.
- The **range** of a delete or move is the slice of the placement order (§6.1) from the first to the last visible element selected, deleted elements between them included. A move's range leaves out each element holding no position write: it stays on `END` (§6.2).
- `move(range, after: index|HEAD)`: let `roots` be the range's elements whose chosen parent (§6.2) is outside it, and `outside` the elements outside the range whose chosen parent is inside it, both in visual order; `pred` the visible element before the range, or `HEAD`. It writes these position writes, each taking a counter, and none for interior elements:
  1. each `outside` element, in reverse visual order, to `pred`;
  2. root 1 to the destination;
  3. root j > 1 to the last element, in placement order, of root j-1's moved subtree: its subtree less the `outside` subtrees.
- A path op into element i → `[dot, 1, [], [nested fragment], [], []]`.
- `replace(items)`: reset `D`, then a creation run. `remove_aspect`: reset `D` alone; the aspect reads absent.

## 6. Linearization
The order of a sequence is a deterministic function of state.

### 6.1 Tree and order
- Each element has an **anchor**: `HEAD` or another element's dot. The children of X are the elements whose chosen position write (§6.2) anchors at X, ordered by that write's sibling key, **greatest first**. Equal keys, copies of one write on two elements, order by dot ascending.
- The **placement order** is the depth-first traversal from HEAD: X, then each child's subtree in order. Deleted and content-less elements are traversed, their children placed, but not read.
- An anchor naming a dot with no element record in the state is a **virtual anchor** until a record of the dot is held: a node of that dot with no position write, so on `END` (§6.2), the elements anchored at it its children. So it is the same whether the element has not arrived, was un-merged, or has had all its writes pruned or gone.

### 6.2 Cycles
1. Every element starts on candidate `cur`; then `prev` (if any), then `END`.
2. While the anchor graph over elements and virtual anchors has a cycle, the cycle's element whose current edge has the least stamp moves to its next candidate. An edge's stamp is its write's stamp, not its sibling key; ties go to the lowest dot.
3. An element on `END` anchors at HEAD below every real stamp, so it comes, with its subtree, after every real top-level subtree. `END` elements order by dot ascending. Virtual anchors are on `END` from the start.

The result does not depend on which cycle is found first.

## 7. Encoding slots
A position that sees several encodings, as when an aspect is upgraded from `string` to `text` (spec/versioning.md §4) or two schemas claim one AK (spec/versioning.md §3), holds a **`Slots`**: an optional **register slot** and one slot per other encoding seen. Slots join pointwise: one encoding by §4.1, and a slot on one side only is taken. A delta has one encoding at each position; only join forms slots.

**Embedding.** After a join each non-register slot `X` is `X ⊔ embed(Reg)`, where `embed` of the register slot `{R: r, write (s, v)}` is:
| target | embed |
|---|---|
| counter, max, min | reset `max(r, s)`; one contribution with dot `s.dot`, its register holding `(s, v)` |
| text | reset `max(r, s)`; if `v` is a string, its i-th char an element of dot `(Derived(s.dot), i+1)`, stamped `(s.ts, Derived(s.dot), i+1)`, chained from HEAD |
| struct, enum, set, map, list | reset `max(r, s)` |

A register with no write embeds as reset `r`. Nothing else embeds.
- **The embedding is the register's**, not the slot's own: a slot's writes at the stamps it uses (a text slot's creations at `(s.ts, Derived(s.dot), i)` with their position writes and chars, a bag's contribution at `s`) are copies of `s`, and exactly the embedding of the register's winning copy of `s` (§4.1): a join replaces any others. A write on such a record under another stamp is a write of its own and stays.
  - Wherever writes are told apart, the embedding goes with the register write: in a map dot's records (§5.6), and in un-merge, expiry and purge (§4.6, §4.7).
- **One reset**: the position's effective reset is the greatest among its slots' and its parent's, and prunes every slot (§4.2). So a register write, a `replace` or a `remove_aspect` in any encoding removes everything older there.
- **One presence write**: a slot's `W` below another slot's is beaten (§4.8) and pruned.
- **Read**: the **chosen** slot's read: the slot with the greatest stamp anywhere inside it, resets included, ties going to the greater encoding id. The position is present iff the chosen slot is.
- **Ops** (§4.5, §9) read the position and write into the slot of their schema's encoding. A slot not held is the register's embedding, or empty with no register slot, and the write creates it.
- **Canonical form**: a slot is dropped when empty or adding nothing to the embedding: `m ⊔ embed(Reg) = embed(Reg)`. One slot left is the position itself. So the slots are a function of the surviving writes.
- `Derived` dots reach the wire through `Sources` when a writer's text insert anchors at an embedded char, and in snapshots.

## 8. Paging and snapshots
Deltas, states and snapshots share one grammar, in which an element array, field map or root table too large for one blob is replaced by links to **pages**.
- **Grammar**: these may be `[Link+]`, LINK-tagged values (spec/data-model.md §5): in `Bag`, `Set`, `Map` and `Seq` the element array; in `Struct` and `Enum` the field or payload map, each field one element; each root table, `Sources`, `Commits`, `Frontiers`, `Absorbed` and `Facts`, each entry one element. `Src` and `Ci` index tables with pages expanded in link order.
- **When**: these are paged iff their plain CBOR, elements inline and nested positions as written, would exceed `PAGE_TARGET`; so it is decided bottom-up. Paging is required above and forbidden below. A relay-only commit's deltas (spec/commits.md §2) are never paged: each is bounded by its blob.
- **Pages** split at content-defined boundaries over whole elements, and links to them go through as many levels of link pages as needed, every leaf page at one depth (exact rules: spec/wire.md §6). A page is a non-empty array of elements or map of consecutive fields, a link page `[Link+]`. One element over `CHUNK_MAX` is a page alone.
- **Blobs**: pages are blobs under random keys, as chunks are (spec/data-model.md §6). A delta links each blob at most once, so equal pages are separate blobs; a reader rejects one linking a blob twice.
- **Items**: a delta's `Fragment` and each of its pages and link pages count at most `MAX_PAGE_ITEMS` items: one for each CBOR head (of an integer, string, array, map, tag, `true`, `false` or float; a tag and its content apart, a map's keys and values each) and one more for each byte of a text string's content. A reader counts them from the heads before decoding the blob, and rejects a delta above the limit.
- **Join**: a reader holds every page before applying its commit's part (spec/commits.md §4). Every page's elements are keyed by dot, so pages can be joined one by one.

### Snapshots
A **snapshot**'s delta stands for an aspect's state (spec/history.md §5). Beside the fragment, its tables tell what the writer had applied.
- `Frontiers := [[Src, ctr]*]`, `Absorbed := [[bytes(32), tid]*]`, `Facts := [Fact*]`, `Fact := by | [by, tid]`.
- **Sources** holds the sources that occur in the fragment (in a stamp, an element or entry dot, an anchor or a sibling key, tombstones included, §3.3 rule 1), and the own source of each session-form commit with a delta on the aspect that the writer holds. The writer holds a commit here while it holds a part of it, as its body or its leftover (spec/history.md §8), of any aspect and however judged; not one it holds the header of alone.
- **Applied**, here, are the writes of a valid delta that is joined, that a held valid snapshot's tables reach, whose writes are gone at the writer, or that has an expiry and is not received. Not applied are those of a delta that is invalid, or otherwise not received (spec/commits.md §4), such as a pending commit's.
- **Frontiers** holds one entry per `Session` source of `Sources`, in table order: `ctr` ≥ 0 is the greatest counter up to which the writer has applied all that source's writes in this aspect. 0 says it applied none contiguously.
- **Absorbed** lists every commit-form commit whose writes in this aspect the writer has applied, and whose source occurs in the fragment or that the writer holds with a delta on the aspect: the commit ID, then its author's 15-byte tid, sorted by ID.
- **Absence**: a commit the tables do not name left no write in the fragment. A reader takes it for that, never for "not received". Neither table is a receipt (spec/validity.md §1.7): they serve covering (spec/history.md §5).
- **Facts** holds one entry per `Commits` entry, in table order: what that commit's writes are judged by where its header is not held, by a purge (spec/history.md §8) and for purge on replace (spec/history.md §3).
  - `by` is the `by` of the commit's delta on this aspect (spec/wire.md §4): its purge-by and whether it is purged on replace. Under `author_or_admin` the entry adds the commit's purge author (spec/history.md §2) where that is not its author, a session's tid or the tid its `Absorbed` entry names. A `Derived` source's entry is that of its underlying source's commit.
  - Statements about one commit **join**: purged on replace where either says so; purge-by `writer` gives way to the other's; two equal ones stay; any other two give `admin`.
  - A writer states the join of what it holds stated of the commit: by its header, and by the `Facts` of every held valid snapshot of the aspect carrying its writes.
- Bad input:
  - a `Frontiers` entry missing, repeated, out of order or naming a source of another kind;
  - a stamp whose ts is above the snapshot's own;
  - a `Facts` `by` that is none of spec/wire.md §4;
  - a `Facts` purge author equal to the author or beside another purge-by than `author_or_admin`, or none there where `Absorbed` does not name the author.

**Values**: a snapshot's copy of a value never outlives the value. So an aspect with writes that expire takes several snapshots: one without an expiry, and one for each time writes end at.
- **Without an expiry**, a snapshot carries its writer's state as it reads once every write with an end has ended: the join of the bodies the writer holds, each without the writes of a delta with an expiry, expired or not, those it holds only from snapshots with an expiry, and those gone at it (§4.7). A write whose delta's header it holds is judged by that delta; one a body without an expiry carries does not end. It carries the live content of every other delta, whatever its purge-by.
  - It covers no delta with an expiry holding a write live (spec/history.md §5). A node holding it but not such a delta reads as without the delta, like any partial receipt.
- **Expiring at T** (spec/history.md §9), a snapshot draws on the writer's state as it reads just before T: the join of its bodies, each without the writes ending before T.
  - For a cover (spec/history.md §4 Purge on replace) its fragment is that state whole. Otherwise (spec/keys.md §11) it is only the writes the writer holds from valid bodies ending at T: those of a delta expiring at T, and a snapshot's copies of writes held only from snapshots with an expiry, none ending later.
  - Every `Frontiers` entry is 0, and `Absorbed` is empty.
  - At T every node drops its body whole, read or not. A copy arriving later joins nothing.
- So a node holding a writer's snapshots of one moment, with and without an expiry, reads at every time what that writer's state reads then, but for later writes.

## 9. Structural diff
A diff of a local fragment `S`, which may be absent, to a new value `v` is a delta with `read(join(S, diff(S, v))) == v`. Its edit script is the writer's choice within these rules.
- **Identity**: an element the script keeps or edits keeps its dot, so concurrent writes into it survive. Only elements it deletes lose theirs.
- **View**: the diff reads `S` through a projection of read values onto what the writer's schema can type, the identity for untyped writes, and compares in it. What its schema cannot type, such as an element with an unknown enum case, is never matched, removed or inserted again, and is left where it is (spec/versioning.md §5). A struct field present in `S` but not in `v` is left alone.
- A field absent in `S` whose value in `v` is its declared default gets no write.
- A replace ignores `S`: a reset, then the diff against absent.
- `S` is compared as it reads now. A gone write reads absent, so its position is written again. A value still carried is matched and keeps its expiry, going then though the new delta lives longer.
