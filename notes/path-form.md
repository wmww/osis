# Path form
> Summary: How a commit states the path each thing it writes is judged along (spec/wire.md §4, spec/crypto.md §4 Path entry): the clear and split forms, why an entry commits to its key, padding, whom a write is by, which path the engine picks, `MAX_PATH_THINGS`, what was rejected.

**Principle: a thing's path is header data, readable exactly by the nodes that judge that thing's parts.** A write is never refused or split for its paths: one commit may write things its author reaches through different holders. The purge-author index 0 is the thing signed as.

## Who reads a path
A thing T's path is read by every node that judges T's parts. An entry opens by a secret that comes with T's roles secrets, which history entries carry past any floor (spec/keys.md §7), or by the key inside any encryption of T's parts. A node with neither never needs T's path: T's content applies nothing there (spec/commits.md §4 Outside the node closure). One that will have it later waits: an entry is judged again as what opens it arrives or goes, and one no key will ever open waits for good.

## One path
- A `Path` `[i, A1, …, Ak, marks?]` writes its end Ak along A1..Ak−1, and every other thing one hop past Ak (the things the end holds a direct grant on, or descending from it by record grants). `osis_commit::Path::to` reads a thing's path off it; `Path::one_of` finds the one path serving every thing's own path, marks included, if any.
- **Marks** (`Path::direct`, spec/wire.md §4 `marks`, spec/permissions.md §1.4 Direct mark): hops marked direct, bit j for hop j; absent where none is marked. A mark goes only on a hop otherwise read as a descent of two steps or more (elsewhere the part applies nowhere), so each list of grants has one statement; a marked and an unmarked path are both valid only where they state different grants. A byte string, not a uint: a path has up to `MAX_PATH_THINGS` + 1 = 65 hops. In one `Path` the bit at the hop past the end marks every thing past Ak and the end has no such hop, so a write of the end beside a thing past it reached by a marked final hop goes split (`one_of` finds no one path). A split entry carries its thing's marks inside its list.
- **What it tells other readers** (Writes across things): every thing's chain up to the end is a prefix of each reader's own path. On the empty path every thing hangs off the author, which "written by the author" shows already (a reading of the requirement: strictly, that the author's role is its own grant and not through a holder is a roster fact; reading it so would split every multi-thing write of own things). On a longer path, a thing T one hop past the end shows its last grant (the end holds a role on T) to the readers of every other thing W written. The clear form is used only where each such W's readers read that grant already:
  - T's key derives from W's (W on T's record chain, every key between derived): W's readers read T whole; or
  - T's last hop is by record grants (T minted with the end, or down a chain so minted) and W's record chain holds T (W minted down from T): W's readers hold W's record chain, T's record on it.
  - Otherwise the commit goes split though one path would serve. So creating a derived thing minted with admin D, beside D's `holds.0`, stays clear.
  - `engine::write::clear_tells_nothing`, `reads_derived`.

## The split form
Layout: spec/wire.md §4 field 2, spec/crypto.md §4 Path entry. The purge author in the clear, then one sealed entry per thing written.
- **Each entry commits to its key.** A thing's path key reaches readers by several routes, and XChaCha20-Poly1305 commits to no key: a writer choosing two keys builds one ciphertext that opens under both, in about a thousand tries. Two readers holding different encryptions would then read different paths. So a reader takes a key for an entry only if the entry names it, and every reader that opens it reads one plaintext.
  - Rejected: a salted hash of the path beside the entry (the salt must be kept from non-readers, so it is key material again); leading zero bytes in the plaintext (rests on a property ChaCha20 does not claim); dropping the tag beside the commitment (one AEAD for every sealed field).
- **Every encryption of T's parts carries T's path key**, so a re-encryption or a copy reaches readers who lack the first key. One carrying a key beyond its parts' things, or one its entry does not commit to, holds nothing.
- **A bad entry harms its own thing alone**: T's parts hold nothing at every reader of T, as bytes that do not match, and the other things' writes stand. A creation under one makes nothing. Nothing is settled before the aspect list resolves.
- **Padding** (Writes across things; `osis_commit::ENTRY_CLASSES`, arbitrary-values: at 0 classes (no padding) the size shows the count exactly; at infinity (`[MAX_PATH_THINGS]` alone) about 1 KiB a thing, too much for every split commit): each entry is padded to the smallest of 4, 16 or 64 listed things at or above its count (115, 309 or 1084 bytes), with room for every hop marked. Real paths list 0 to 3 things, so nearly every entry is 115 B. What stays visible: that a thing's path lists more than 4 (or 16) things, and, to every reader, that the commit is split (its things' paths are not one `Path` the clear-form rule allowed).

## Whom a write is by
- One purge author per commit, a member of every thing's path: the author, a listed thing, or the thing written; it must be among each thing's members.
- `act_as(X)` states the path to X, X, then X's path to each thing, X as purge author. Where some thing written is reached through no path naming X, the write is refused (`Error::Permission`, `engine::write::stated_paths`): a write acts only as things on its chain. What it gives up: labelling a write as by an identity whose authority does not reach what it writes; granting X a role gives the same label with a checked path.
- A write by the thing it writes (`[…, T]` on T) is purged by no request in its author's right: a request's chain never holds the thing it is on (roles-model `a_write_by_the_thing_it_writes_is_purged_by_no_request_by_author`).

## The engine's choice
Each thing's own path with the fewest grants, then the fewest direct marks (`write::path_with`). So a far mint ancestor's own direct grant is stated before the descent, and the write rests on that one grant: a removal further up the chain does not drop it. Through X where acting for X. The clear form where it serves and tells nothing, else split. Never a longer route for one thing so that one path serves all: a part rests on its stated path's grants alone.

## Role paths
A role commit writes one thing and states one path in the clear, the shortest giving what the write needs (`engine::write::role_path`). What the path must be follows from what is written (spec/permissions.md §2.3):

| write | path |
|---|---|
| grant, change or removal by an admin | the author's admin on the target |
| a grant the author gives itself on a thing it reaches by descent | to the mint admin, then the mint admin: the empty path would end at the actor granted, and be a self-removal |
| self-removal | empty where the actor is the author, else its admin path to the actor, then the actor |
| may-grant grant | each grant giving the role, and admin or the flag |
| finalize | write at least, and at least the ended grant's role |
| a join by a link | L's grant on K: the empty path |
| keys alone | write on the thing |

## Why MAX_PATH_THINGS is 64
A resource bound against hostile input (class R, notes/arbitrary-values.md): past it a writer refuses the path and a decoder rejects the header, alike everywhere. At 0 no write could go through an actor, so the bound must be at least the deepest nesting of actors anyone builds: a few levels (account, organization, a team in it). Unbounded, one commit's path costs every reader a point query per hop (a descent's per record grant) and, while unjudgeable, a wait on a record per listed thing: a junk path of n made-up things parks a commit on n records, n set by the writer alone. 64 keeps a path's hops, and so a part's waits and point queries, at most 64 and a `Path` at most about 1 KiB; it hurts only an actor nested 65 deep. Any value well above real nesting serves.

## Bytes
An own thing's path costs 2 B; each listed thing 16 B more; a direct mark 2 B. A split commit costs 3 B and 117 B a thing (up to 1087 B past 16 listed things), and 38 B a section for its key. They count against `MAX_BLOB`, so a commit that just fits in the clear form is refused in the split form.

## Rejected
- **Refuse or split a multi-path write**: a write is one commit or refused, never split (spec/overview.md, Commits), and refusing one loses writes users make.
- **Reading a hop as direct or descent by the direct grants held** (no mark): any admin of T, by granting the ancestor a lesser direct role, would turn its earlier writes by descent into writes through that grant (roles-model `a_hop_read_by_the_direct_grants_held_lets_another_admin_void_a_mint_ancestors_writes`).
- **Listing every thing on a path** (no descent): 16 B per nesting level on every commit.
- **A salted hash per thing, each path in its sections**: a path is header data; in a section it is missing exactly where header readers need it.
- **The key in the header alone**: a re-encryption under a later key reaches readers lacking the entry's.
- **Always sealing a commit of several things**: 117 B a thing on every one.
- **One search for a path serving every thing**: rests a part on a longer route than its own.
- **A purge author per thing**: names an actor on another thing's chain.

## Writes across things
- A write may span things reached through different paths, and is one commit.
- What a reader of one thing learns of another written with it: that the commit is split, and that a path lists more than 4 (or 16) things. The empty path reads as "by whom": that the author holds a role on what it writes is what "written by the author" shows.
- `MAX_PATH_THINGS` refuses a write through 65 actors or more. Lifting it costs every reader a point query per hop, set by the writer alone.
