# API design philosophy
> Summary: Tess's rules for the public `osis` API and the checklist for every API addition or edit. The API as it stands: notes/api.md.

Applies to any change to what the `osis` crate exports, and to whatever else apps or the CLI's users see of it.

**The core API exposes osis.** It is not a grab bag of common ways to use osis: a convenience that encodes one way of arranging things (what an account is, what a home holds, how a chat is laid out) belongs in a library above core, and only where the logic really is reusable. Cruft of that kind in the `osis` crate is removed when met, ahead of Tess's in-depth API review.

## Goals
- **Simple**: an absolute bare minimum of concepts exposed.
- **Complete**: everything an app could reasonably want to do is possible. It need not be sleek or compact; a few more lines beat another concept or another function.
- **Consistent**: one concept has one word and one shape everywhere. Having used part of the API, you can guess the rest.
- **Robust**: every call behaves predictably, and failure is visible.

## Rules
- **One way.** There are never two ways to do one thing without a very good reason, written down at the definition. When a new call covers an old one, the old one goes in the same change.
- **Fast by construction (Tess; notes/principles.md).** The most ergonomic way to use the API also gives the right performance.
- **Step back.** Before adding to the API, look at the whole area and how it should feel to use. The easy move, adding a function or a knob to what exists, is how every problem below arrived.
- **No leaks.** Things inside the core stay inside, however easy they are to expose. A word from the implementation (a unit, a rotation, a snapshot) needs a reason an app must know it. Sizes, caps and tuning constants are not API.
- **Name what a thing is, not its common use.** A peer is a peer, even when it is a sometimes-on laptop with no public IP; never a "server". Spell words out over abbreviations.
- **A rename replaces a concept, not a word.** If a sentence reworded around the new term still leans on the old idea, the idea is the problem: rewrite what it says, or change the design. When a rename isn't working, stop and say so.
- **Churn is good.** Until Tess opens the stability discussion, renames and reshaping are cheap and welcome. Call counts in tests are never a reason to keep a shape.

## Public docs
What `cargo doc` shows is for someone who has never seen this project.
- Say what a thing is and does, in plain words. Don't restate its name or where it sits, lean on internals to explain, or list undefined terms.
- Rendered docs never cite notes/ or issues/; ordinary comments may. A spec reference is rarely wanted.
- Less is more. Often the fix is to say less.
- Performance: state a cost only where it matters to the choice the reader is making, in what they can see ("a thing shared directly or given another admin"). Hedge and compare ("may be up to ten times lighter"), never measured figures.

## Patterns to flag and fix
- `do_x()` beside `do_y()`, where Y is a superset of X: remove `do_x()`.
- Two functions that should be one generic one.
- One function with many knobs that should be several. Tell-tale signs: a field that applies only to some calls, fields that override each other, or doc text that says "only when" or "ignored unless".
- A function centered wrongly: `do_x(actually_do_y: bool)` should be `do_z(x_or_y: enum)`.
- A convenience wrapper over another public call.
- One operation under two names, or two operations under one name.
- An argument with a magic value, such as an empty list meaning "the default".

## Choosing a shape
Re-decide the shape whenever an area changes; don't inherit it. No shape is right in general:
- Could any value be built that means nothing? Fields that exclude each other want an enum; fields that vary independently want a struct.
- Does the return type or the contract change with the argument? Then these are separate functions. If only the target changes, it is one function with an enum.
- Do similar calls in this API use the same shape? A different shape needs a reason.
- Can the compiler reject the misuse? Prefer that over a runtime `Invalid`.

## Standing rules
- **Plain values and listeners**, no CRDT concepts, no conflict UI. A lost concurrent write looks like any last-writer-wins loss. No correctness depends on surfacing something to a user.
- **Atomic, not isolated.** A write is one commit or is refused. Concurrent commits merge, so an app's invariants must hold under merge.
- **Storage is invisible.** Nothing an app can observe depends on how osis stores or keys a thing; the docs may say where a cost differs.
- **Untyped access works** on any stored data. Large values are usable both materialized and streamed.
- **Local and synchronous.** Every data operation completes against the local store with nobody online. Only what waits for another node is `async`, and those futures are runtime-agnostic. They take no timeout, and dropping one leaves nothing half done. A wait that is sure never to finish fails instead; one on `Stranded` fails too, though it is not sure never to finish.
- **Explicit where a wrong default is silent.** Where a default is safe, default it.
- **One `Error` enum** with stable categories. What is absent reads as `None`.
- **Never faked.** A call that cannot be answered says so. A connection failure is `Network`, never another source's answer and never a default value. A call that may fail returns `Result`.
- **Listeners fire for local changes too**, in commit order, after the commit is durable. No callback runs under a lock.
- **Aspect names are static.** An app or library declares its aspects in a `.osis` schema and uses the keys generated from it; it never builds an aspect name at run time (from a date, a counter, an id). Looking a key up by name (`Osis::aspect_key`) is for generic tools that show whatever is stored. A cost that grows with one aspect is fixed in the engine, for every app, not by spreading data over more names.
- **Engine access is not app API**: `osis::internals`, for `inspect` and test harnesses.

## Checklist for an API change
1. Can an existing call do this, perhaps generalized? Then generalize it; don't add one.
2. Does this make an existing call redundant? Remove that call in this change.
3. Is every new word necessary, and is it the word already used for this concept?
4. Does anything expose an internal concept, or a number an app has no use for?
5. Is the shape still right for the whole area, by the tests above?
6. What happens on a handle connected to another node, offline, on a deleted thing, and with an empty argument? Is each predictable and visible?
7. Update notes/api.md and the doc examples in `core/osis/src/lib.rs`; picked numbers pass notes/arbitrary-values.md.
