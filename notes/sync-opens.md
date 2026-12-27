# Sync: opens
> Summary: osis-sync's `opens` module: what a peer is served as, what two nodes share and how a reconnect finds it again, when a role's end is told, whom a duty waits for, and why each is so.

Spec: spec/sync-opens.md. State: the module docs of core/sync/src/opens/ (mod, prove, share, show, holds). It asks the engine through `opens::Holds` alone, so its tests run on plain facts (core/sync/tests/it/opens.rs).

**Principle**: what a peer is served follows from what it proved on this connection and the grants held here now, judged again as either moves. No word of the peer's decides it, and no record does: a record only saves saying again what both know.

## Roles
- **A peer counts as every actor whose grants give read to one it proved**, so an account's nodes prove the account once, and a revoked node costs the others nothing: no proof is asked again, nothing is taken back and named again (`rotation::`).
- **Each side of a fork is judged whole by itself.** A role put together from a path on one side and a grant on the other is nobody's.
- A blind store serves by every side, so it keeps what any side needs (notes/forks.md, Blind stores).

## A role that ended
- A party must hear that it lost a role, or it reads on what it has. It is told where its role ended, where it **fell below read** (a lowering to sync ends the thing unit as a revoke does), and where what it lost was a role on an actor further up, whose permissions unit alone it may sync.
- Told once per connection and write, whatever number of things the write ends a role on.
- **Show** is the other way round: whoever is refused by a peer that lacks its newer grant shows it. On a fork that takes the writes which void the one against it too, or a store holding one side's revoke refuses that side's party for good.

## Records
- **Held-set log**: how a node finds what changed since a peer was last told. It keeps, at positions of its own, one entry per unit it may name, at the latest change of how or to whom. A unit named no more leaves a mark until every record was told. A record whose position is below a dropped entry finds again.
- What is stated and not answered is owed again on the next connection as it stands then, so a lost message costs one statement. Where the unit is no longer shared here, the statement ends it first: the peer, which may not have heard of the end, would else read on from its old place in a log that went on without it.
- Both sides name the latest position of the other's they hold. A store restored from a copy names one too old, and the pair finds again from the start.
- Past the budget the record longest unused goes, whoever it belongs to (issues/resource-limits.md).

## Waiting
`waited` says whether some peer may still bring something of a unit: one sharing it, by a connection or a record, that the grants give a role; one connected and not yet found; one named the unit and not heard. One never met is waited for by nobody.
