# Sync test harness
> Summary: The harness osis-sync's tests run on (`tests/it/harness`): product nodes on one thread and one clock, fixtures, faults and lies, scripts and shrinking, the reference check, tracing.

The marginal test is cheap: it pays only for the changes it makes to a world someone already built. Everything it runs is the product's sync code.

## Architecture
- **One world, one thread.** `World` holds nodes, a link fabric (`Net`), one manual clock with a skew per node, and a seeded rng.
- **Determinism**: a world is a function of its seed. Sync's product code keeps no hashed collection (policy `sync_hashed`), since iterating one into an action order reorders rng draws.
- **One node type**: engine, store and sync as the product runs them. A blind store is an ordinary node granted sync.
- **Hostile peers are scripts** (`lies.rs`): `lie(i, Some(Lie))` passes node i's outgoing frames through a lie and the real encoder. It signs only with its own keys.
- **Outputs are applied in one place**, `World::deliver`, through `osis_sync::apply` (notes/sync-driver.md).
- **Real crypto and the real store** over an in-memory device. A fake suite would hide what every hostile test is about.

## The seam
The sync core does no I/O (`Node::handle(Input) -> Vec<Out>`); `trait Links` carries its outputs. The product's `TransportLinks` runs over osis-transport. The harness's `NodeLinks` runs over `Net`, a queue of real encoded frames routed by a network map (`harness/netmap.rs`: LAN segments, NAT, relays). Only a few loopback tests run the async driver.

## What a world offers
- Fixtures (`fixture`): `two_nodes`, `contacts`, `siblings`, each built once per process by the product's own flows and copied. Two live copies of one fixture in a test are refused, as they would reuse nonces.
- Nodes: `add_node`, `pair(i)`, `add_bare_node`; `write(i, f)`, `engine(i)`, `status(i)`, `store(i)`.
- Faults: `partition`, `cut`, `heal`, `power_off`, `skew`, `net.loss`, `net.mute`, `disk_fault`. A failed durable write closes the node, which opens again at once.
- Time: `run` delivers until nothing is due within `horizon_ms` (an hour). `flush` delivers only what is due now: use it for a rule that acts at once. `advance(ms)` is for tests about time.
- Caps: `RULE_CAP`, `WIDE_CAP` and `STORM_CAP` bound one run's deliveries, `WRITE_CAP` what nodes write while the clock stands, `ROUND_CAP` the rounds per step. A hand world may raise `w.cap`.
- Each `run` ends with quiet checks (`harness/quiet.rs`): every body that must be held reaches each caught-up reader.
- A test of one node's duty silences the others sharing it (`Lie::Withhold`), or the first to act hides whether this one would.

## Scripts, shrinking, replay
A random layer generates a `Vec<Step>`, and a failure prints seed, script and replay call. `OSIS_SYNC_SHRINK=1` shrinks it, under `tools/heavy`. Any byte change moves which seeds fail, so the thing to keep in an issue is the script. The shrunk script is a debugging aid, never the test (notes/principles.md, Never pin a seed).

## The reference check
`history.rs` judges hand worlds at quiet. Each account has a twin handed every commit. A node reads a thing only as its account's twin reads it, a removed node reads and keeps nothing, and some node holds a body of each value read. A node holding or reading too little is caught only where a test asserts it. A test calling `check` builds its world with `oracle_world`; others pay nothing for the reference.

## Trace
`OSIS_SYNC_TRACE=<nodes>[:<only>]` prints, per delivery to a named node, each message decoded and the store entries and commits gained or lost. `<nodes>` is `all` or indices; `<only>` is text a line must hold (`t<k>` is thing k). Decisions with no message of their own are noted through `osis_base::trace`: verdicts, lost access, opens. `World::lost_body`, `why_role` and `members_of` explain a missing body, a role and a read.

On a real node in a debug build, `OSIS_NODE_TRACE=all|<only>` on a CLI command or an osis `it` test prints the same lines to stderr. Each step scans held entries, so it is slow.
