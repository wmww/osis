# API design philosophy
> Summary: How the public `osis` API is changed, the nine statements its surface follows from, what each leads to, and the checks for a change. The surface itself: notes/api.md.

Applies to whatever the `osis` crate exports, and to what the libraries above it and the CLI show of osis.

## How the API is changed
**Motivation flows one way** (Tess): vision/abstract-model.md, hers, gives the philosophy below; that gives the API; the API gives both the code under it and the apps above it. Nothing flows back as a wish.

**What flows back is evidence.** An app that is awkward or impossible to write, or an implementation that cannot keep a promise, shows an error somewhere up the chain, seldom at the place where it hurt. Walk up until you find it:
1. Does the API depart from the statements? Mend the API.
2. Are the statements wrong, or silent? Mend them, then hold the whole surface against them again.
3. Is the model wrong, silent or odd? That is Tess's: an issue tagged `tess-call`, in plain words. Never work around her.

Then let the consequences come down, and rewrite both sides of the API where they lead there. What calls an item today, or what lies under it, is no argument for its shape. **A missing function is the last explanation to try.**

*A walk.* Lists sorted by last change need the time of it, so a call `changed(t)` was added. Two devices then sorted one list differently: it read commits that a node may forget. The code did what it was told. The API had promised history where the model promises it only where it is kept (statement 7). So the call goes, and an app that sorts by a time writes that time.

**In a job**: change the statements or the listing in notes/api.md first, and read both whole. Land an area whole, with its callers moved and its old calls gone: no adapters, no second way. Then look again at what the change made needless. **The test is the port**: the CLI, chat and the app, written against the surface, do all they did. Longer is fine. Guessing, polling or reaching inside is not.

## The goal
**The fewest calls, types, cases and options that expose all of osis** (Tess). More lines at the caller and more work below are fair prices, within reason. Two things justify an item, in this order:
1. osis does something that nothing else here reaches.
2. It closes a footgun, which is named at the item.

Leaving out something osis does is no way to be small: what an app can no longer do is a loss, and is told to Tess.

## The statements
**1. The model is the whole vocabulary.** A type is a noun of vision/abstract-model.md, a call is an act or a question about one.
- An app's author has to know things, aspects (values and signals), references, actors, roles, commits and their history, and that a node holds what its node root reaches.
- They never need keys, rotations, units, snapshots, vouches, connections, caps or tuning numbers. A call that exists because of one of these is a fault to walk up from.
- One handle, wherever its node is: what works here works through a connection to a node elsewhere, but for what its roles do not allow.
- One concept has one word everywhere. A rename replaces a concept, not a word.

**2. What osis keeps as data is read and written as data.** If an aspect holds it, that aspect is how you read it, and how you write it where you may: a name, a setting, who holds which role, a node's clients, what the node has to tell.
- A call exists only for an answer that no aspect holds (your role, how a thing syncs), or an act that is no edit and no fire (giving a role, destroying).
- What there is to read can be found by reading, with no schema and no name known beforehand: from the node root to each thing it holds, to each of its aspects.
- A lasting setting is an aspect, never a call or an option. What is true of one write alone is said on that write.

**3. Everything that is read can be watched, in one way.** Read it through a `Watch`, and you are called when it would read otherwise.
- What one reading of a watch sees is of one moment. A watch may write: it is called again only if what it read reads otherwise.
- So no read has a listener of its own, and nothing waits: waiting for something is watching for it.
- A fire is an event and may be held by nobody, so it alone is heard: `on_fire`.

**4. What is written together is one `Write`**: one commit, by one actor, whole or not at all. Creating, editing, firing, purging and reverting are all operations of it.
- It is refused before anything applies. Whether something could be done is a question, so a read (statement 3), and no write made to be dropped. `revert` still answers so: issues/ui-thread-waits-on-node.md.
- What the model makes a commit by itself, a change of roles, is a call named for the act.

**5. Say what is to be, not how to get there.** `set` makes a value equal for as long as the write lasts, `set_role` makes a grant equal. Raising, lowering, revoking, leaving and ending a link are then one act.
- Where making equal would silently undo somebody else's work, say what you started from: `edit(base, new)`.

**6. Everything here is done at once; only another node is waited for.** What is done against this node completes whoever is online. The two calls that need another node are `async`, take no timeout, and leave nothing half done when dropped (a `redeem` is then finished without the caller).

**7. What is not known is said, and nothing is told that turns on luck.** `None` is absent here, an error is "cannot say", and neither is ever a default or another source's answer.
- Two nodes that hold the same commits and have the same roles are told the same: never what a node merely still holds, nor when something reached it.
- History is shown where the thing keeps it, never because a node still has it.
- An author is shown only where it is verified.
- Errors are told apart by what a program would do differently, and no further. Each says in its docs what that is. What others did wrong is a notification, never an error of the call that met it.

**8. What does harm when left unsaid is asked for.** It has no default, and where it can, the compiler refuses to go on without it: who administers a new thing, whether somebody reads what came before them, that a thing is to be left without an admin. What does no harm is no option at all: it is done, or not done, and the docs say so.

**9. Arrangements are made above.** What can be written with these calls, with no race, guess or look inside, is not in osis: an account, undo, a text editor's session, a chat. It is a library where several apps need it, else the app's own.

## What follows
- **Choosing a shape.** If only the target changes, it is one call. If the contract changes, it is two. A value that could be built and mean nothing wants another type. An argument with a magic value, a doc text that says "only when" or "ignored unless", and a flag that turns one act into another are each two things in one.
- **Values are plain.** No merge concepts, no conflict to settle. An app's invariants must hold under merge, as commits made apart both count.
- **Names say what a thing is**, not its common use, and spell words out. The costly choice is named for what it does.
- **No cleverness**: no operator tricks, no macro where a function does, no generic shape a reader has to work out. From one call you guess the next.
- **The easiest way to write it is the fast way** (notes/principles.md, Fast by construction).
- **Aspect names are static**: declared in a schema, never built at run time from a date or an id.
- **Engine access is no API**: `osis::internals` serves `inspect` and test harnesses. What only tests need is there or nowhere.

## Public docs
What `cargo doc` shows is for someone who has never seen this project.
- Say what a thing is and does, in plain words. Don't restate its name or where it sits, lean on internals, or use words not introduced.
- No pointers to notes/, issues/ or spec/; ordinary comments may have them.
- Less is more. A cost is stated only where it matters to the reader's choice, hedged and compared ("may be up to ten times lighter").

## Checklist for a change
1. Which statement does it follow from? None: it goes, or a statement is missing.
2. What becomes impossible without it, or which footgun opens?
3. Does it make another item needless? That one goes in the same change.
4. What happens offline, through a client, on a thing not here, destroyed or pending on a fork, and with an empty argument?
5. notes/api.md and the examples in `core/osis/src/lib.rs` follow; picked numbers pass notes/arbitrary-values.md.
