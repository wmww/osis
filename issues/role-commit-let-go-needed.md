# A let-go role commit loses what later arrivals read of its body
> Summary: Letting go of a role commit giving nothing (spec/validity.md §4 What a node keeps) drops what its body says of the grants it writes: the holder each `roles.0` entry it creates is keyed by, and which grants it writes. Two judgements of later arrivals read those of held role commits of any validity, so the node letting go judges a later arrival unlike one keeping all; `disputes::letting_go_reads_as_keeping_large` finds both. The name route has no test.
> Priority: normal
> Tags: tests, keys, engine

## Traced (checked, by probes in the differential)
- **Waiting** (spec/permissions.md §2.1): `OSIS_LETGO_START=626779744958 OSIS_LETGO_SEEDS=1 cargo test -p osis-engine --test it -- --ignored --exact disputes::letting_go_reads_as_keeping_large` (also 626779744992): disputes.rs "gives at the reader keeping all; the one letting go holds other parts of it". A grant C (in no pass applied) is let go at reader 3 (`retention::let_go` unkeys its entries). A removal R resetting C's entry arrives later: at 3 the creation is unknown, so R waits (`validity::grant_ops`, `Indexes::unresolved`) and applies nothing; at reader 4, R resolves, applies, gives and keeps C by `Indexes::read_by`.
- **Unjudgeable path** (spec/commits.md §4 Unjudgeable): seed 38 (`OSIS_LETGO_START=38 OSIS_LETGO_SEEDS=1`, at the small default size since what some pass applies gives): "letting go and fetching never settle". b's grant on t (Dropped, in no pass applied) is let go at 3; b's later `keys.0`/`secrets.0` commit on t, let go and wanted again, arrives and pends `MissingChain(b)`: no held grant write on (b, t) before it (`validity::unreached` reads the walk's held writes). At 4 it is held whole. The differential counts its missing parts for ever.

Untraced, likely one of the two: a roster read otherwise at the reader letting go (`OSIS_LETGO_START=751990763001`, also seed 198 at full size), and the other full-size seeds (116, 169, 217, 248).

Fetching the let-go commit back when such a later arrival needs it does not settle: once judged it gives nothing and goes again, and the later commit turns waiting or unjudgeable again (`apply::unjudgeable` reads the same writes for held commits).

## Direction
Letting go keeps, beside the header, what the body says of the grant writes: per entry it creates, its target, grant aspect, dot and holder key; per grant write, its grant. Persisted with the commit (both open paths read it: the fast index and the rebuild from bodies), gone when the header is forgotten (`apply::unindex`) or its thing leaves (`retention::needed`). `grant_ops`/`reads_of` and `unreached` read it as they read held bodies. A let-go commit kept by a reader that gives (`Core::judge_gives`) then counts missing like any let-go commit whose verdict moved. A new kind of permanent data: notes/growth.md.

## The rule as built
A let-go commit is missing again when a role on a thing it is on moves, on that thing or on one above it (tested: `disputes::a_grant_let_go_is_wanted_again_once_its_lowering_is_void`, `disputes::a_grant_let_go_below_its_lowering_is_wanted_again_once_that_is_void`), a side is chosen there (tested: `disputes::of_the_other_side_only_the_contested_write_is_kept_and_switching_fetches_the_rest`), or a held valid `keys.0` body names it (untested).

## The name route
A lowering void at N let go; later a keyset of M carrying it reaches N through M's units while a source still shows the lowering's entry; the lowering must count missing, and once brought the keyset counts as arrived (`Core::keyset_names_held`). Where no source shows the entry any more, N forgot the header and nothing is owed (gone alike).
