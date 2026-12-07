# A role commit let go as giving nothing is needed later
> Summary: spec/permissions.md §5.1 What a node keeps lets a role commit giving nothing go once no entry keeps it, and nothing fetches it again when a later commit makes it needed: a grant write a lowering dropped, once a later commit voids that lowering; a cause or carried lowering whose namer (a keyset, a grant's record) arrives only after it was let go, by a route that does not carry it.
> Priority: normal
> Tags: security, keys, perm, engine, sync

A face of issues/diverged-while-held.md.

The rule: a grant write the walk does not apply gives nothing and goes once no entry keeps it (`Core::judge_gives`; past its bringer's budget, spec/sync-store.md §5 Peer budget), and no node keeps an entry of a body it judges invalid in its own store. Keeping every such write instead hands a hostile writer unbounded storage (compare issues/dispute-writes-kept-uncharged.md, the kept side of the same rule). A commit a held valid keyset or `keys.0` part names (a carried lowering, a left-out cause) is kept while named, whatever its verdict, so nothing named is let go under a keyset or standing that waits on it.

Some let-go role commits are needed later without any side being chosen. Only a side choice pulls anew (`Engine::choose`).
- **A grant write that later gives**: a grant write a lowering dropped, once a later-held commit voids that lowering; a grant write whose writer's own grant arrives after it was let go.
- **A name arriving after the named was let go**: a lowering void at N goes; later a keyset of M carrying it reaches N through M's units, whose entry of the lowering N already passed. The keyset never counts as arrived at N, so a party its rotation removed for real stays sealed to at an older keyset of M until something else rotates M; a grant boxing that keyset holds its holder's standing waiting. Under A's units the copies travel with the keyset or grant (spec/crypto.md §4 Carried), so this needs M's units alone. Cause guessed, no test yet.

Wanted: a role change that can turn a let-go write valid (any grant newly applied or lowering newly void on its thing), and a name newly held, fetch it again (spec/sync-judgement.md §3 Dropped bodies: "valid again, the body counts missing and is fetched"; notes/convergence-design.md). A test: lowering L drops b's grant g at a reader past b's budget, then the mint admin's removal of L's author (earlier point) arrives; g must apply.
