# The node closure (engine)
> Summary: How the engine holds spec/sync-set.md §1-§2: the design rules, who owns each stored row, the closure kept by edits, the role a node acts with, how a grant is learned, writing only what is held, fetching again, what is held of a commit's parts outside the closure.

**Principle**: a node holds exactly what its node root reaches by strong references. The structure (`closure/mod.rs`) is kept by edits, each costing what it changed.

## Design rules
- **A strong grants nothing.** It says the target belongs to this closure, and anyone knowing a tid may write one. Removing one revokes nothing.
- **A thing goes when its last reference goes.** That is the intended result, never a risk to design around.
- **A weak keeps nothing.** What a node keeps outside its closure is only what held things need (spec/history.md §12).
- **No set only grows.** Every stored row has an owner.

A sync unit stops where its thing has no read access to the next one. So a thing granted read on a large table carries just the rows it references.

## Storage owners
Tess: every stored row is attributable to what the node holds, and releasing everything returns storage to the node's own things. A row goes in the transaction its last owner goes.
- **Things in the closure** own all that is held of them. One outside is kept only while a held thing needs it (`retention/needed.rs`), and then only its record, role parts and secrets.
- **Store entries** belong to units being synced; **peer records** are bounded by a budget; the node's identity rows are always held.
- **Derived rows** are owned by what they derive from, and follow it: never a sweep.
- A copy kept after a revoke belongs to the user, until erased.

## The structure
- **The node root** is the walk's start. Nobody else has a role on it, so its references reach no other node. Its writes go in commits of their own, so no reader of a shared thing sees them.
- Each thing reached is read or kept in a blind store, by the node's role on its grants, whether or not its key has come. One whose grants are not held is **wanted**. Every thing also brings the key unit of each actor it names, one step and never further (`State::names`, closure/units.rs). An actor its hidden parts name is waited for whether or not its record opens to the thing (`actors_claimed`), as that is told by the record; everything else goes by `State::actors_of`, which holds true ones alone.
- Two trees share this: the node closure, and the sync set, where what another node of the account syncs leads nowhere.

## The node's role
- Whom the node acts as (`State::node_actors`) is read from the grants alone; what it can sign as (`State::signs`) also from the seeds it holds. So a node whose new seeds have not come reads and keeps as before, and only writes less.
- `Engine::role_on` is the role a write is checked by: the best of those it can sign as. A link's actor gives at most read.
- `State::role_here` decides what the node reads and keeps. The closure reads the role and the role reads the closure, so they settle together.

## Learning a grant
A grant is data of its target. A grantee learns of one by syncing the target, by following a strong to it, or by being told by a locator (spec/permissions.md §2.4). Core tells a grantee nothing, and a grant nobody is told of is a valid state.

## Writing
**A node writes only what it holds** (`Error::NotHeld`), checked after the transaction settles, so holding and writing in one transaction passes. Otherwise a node could read its own write on a thing outside every closure, never released. Vouches owed on a thing not held wait until it is.

## Fetched again
A thing newly held is pulled from the start at every source, and the node's own deletion marks on it end: it may have been released and reached again. The exception is a thing whose record came in the pass still in flight with nothing of it dropped since (`needed::Waits::brought`), so a thing made elsewhere pulls nothing twice. Content goes out only through two functions, so none is forgotten around that mark.

## Pending carriers
What a node holds of a commit's part on a thing, the same in every order of arrival (engine `tests/it/history`: every history, in every `Way`):

| the thing | record, role and secret parts | content part |
|---|---|---|
| held | applies | applies |
| not held, its record is | applies, kept while needed | waits, then counts as never received |
| not held, nor its record | applies once the record is known | waits while something carries it |

A commit whose every held part cannot be judged pends whole. Applying its header alone would count it on things nothing here judges. The carriers themselves: notes/pending.md.
