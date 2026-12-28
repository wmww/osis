# Path form
> Summary: How a commit states the path each thing it writes is judged along (spec/wire.md §4, spec/crypto.md §4 Path entry): the clear and split forms, why an entry commits to its key, padding, whom a write is by, which path the engine picks, `MAX_PATH_THINGS`, what was rejected.

**Principle: a thing's path is header data, readable exactly by the nodes that judge that thing's parts.** A write is never refused or split for its paths: one commit may write things its author reaches by different actors.

An entry opens by a secret that comes with the thing's roles secrets, or by the key inside any encryption of its parts. A node with neither never needs the path; one that will have it later waits.

## One path
- A `Path` `[i, A1, …, Ak, marks?]` writes its end Ak along A1..Ak−1, and every other thing one hop past Ak. `osis_commit::Path::to` reads a thing's path off it; `Path::one_of` finds the one path serving every thing's own path, if any.
- **Marks** (`Path::direct`, spec/permissions.md §1.4 Direct mark) say that a hop is a direct grant where it would be read as a descent of two steps or more. A mark goes nowhere else, so each list of grants has one statement.
- **When the clear form tells nothing** (`engine::write::clear_tells_nothing`, `reads_derived`). On the empty path every thing hangs off the author, which "written by the author" shows already. On a longer one, a thing T one hop past the end shows its last grant to the readers of every other thing W written, so the clear form is used only where W's readers read that grant already: T's key derives from W's, or T's last hop is by record grants and W's record chain holds T. Otherwise the commit goes split though one path would serve.

## The split form
The purge author in the clear, then one sealed entry per thing written.
- **Each entry commits to its key.** A thing's path key reaches readers by several routes, and XChaCha20-Poly1305 commits to no key: a writer choosing two keys builds one ciphertext that opens under both, and two readers would read different paths. Rejected: a salted hash of the path beside the entry (the salt is key material again); leading zero bytes in the plaintext (a property ChaCha20 does not claim).
- **Every encryption of T's parts carries T's path key**, so a re-encryption or a copy reaches readers who lack the first key.
- **A bad entry harms its own thing alone**: T's parts hold nothing at every reader of T, and the other things' writes stand.
- **Padding** (`osis_commit::ENTRY_CLASSES`): each entry is padded to the smallest of 4, 16 or 64 listed things at or above its count (155, 469 or 1724 bytes). Real paths list 0 to 3 things. What stays visible: that a path lists more than 4 (or 16) things, and that the commit is split. With no classes the size shows the count; with the largest alone every split commit pays 1 KiB a thing.

## Whom a write is by
- One purge author per commit, on every thing's path: the author, a listed thing, or the thing written.
- `act_as(X)` states the path to X, X, then X's path to each thing, X as purge author. Where some thing written is reached through no path naming X, the write is refused (`engine::write::stated_paths`): a write acts only as things on its path.

## The engine's choice
Each thing's own path with the fewest grants, then the fewest direct marks (`write::path_with`). So a far mint ancestor's own direct grant is stated before the descent, and a revoke further up the chain does not drop the write. Never a longer route for one thing so that one path serves all: a part rests on its stated path's grants alone.

## Role paths
A role commit states one path in the clear, the shortest giving what the write needs (`engine::write::role_path`):

| write | path |
|---|---|
| grant, change or revoke by an admin | the author's admin on the target |
| a grant the author gives itself on a thing it reaches by descent | to the mint admin, then the mint admin: the empty path would end at the actor granted, and be a self-revoke |
| self-revoke | empty where the actor is the author, else its admin path to the actor, then the actor |
| may-grant grant | each grant giving the role, and admin or the flag |
| a join by a link | L's grant on K: the empty path |
| keys alone | write on the thing |

## Why MAX_PATH_THINGS is 64
A bound on hostile input. One commit's path costs every reader a point query per hop and, while unjudgeable, a wait on a record per listed thing: unbounded, a junk path of n made-up things makes a commit wait on n records. It must be at least the deepest nesting of actors anyone builds, a few levels. Any value well above that serves.

## Rejected
- **Reading a hop as direct or descent by the direct grants held** (no mark): any admin of T, by granting the ancestor a lesser direct role, would turn its earlier writes by descent into writes through that grant.
- **Listing every thing on a path** (no descent): in a split commit an entry's size class would show readers of the other things how deep a thing sits (issues/spec-rewrite.md, 49).
- **Always sealing a commit of several things**: 117 B a thing on every one.
- **A salted hash per thing, each path in its sections**: in a section it is missing exactly where header readers need it.
- **A purge author per thing**: names an actor on another thing's path.
