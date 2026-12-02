# Promises dropped or reworded when the requirements file went
> Summary: Five promises of the old requirements file that were dropped, moved out of the spec, or reworded to match the build when its items went to their spec and notes homes; each needs Tess's yes or no.
> Priority: low
> Tags: tess-call, spec

Each item says what changed. A yes leaves it as it is now; a no puts it back where the brackets say.
1. **Anonymous writes**: "a write hides who made it only by its author's deliberate choice, never by default" was dropped. Every commit names the thing it is signed as (spec/permissions.md §1), and no way to hide the author is designed. [spec/crypto.md, Readers, if hiding the author is a feature osis should keep room for.]
2. **Runs in browsers**: the old Purpose said osis runs in browsers. notes/architecture.md says core is wasm-friendly, but no note or spec promises a browser build. [notes/architecture.md, as a target.]
3. **Scale and cost are notes now**: the sizes osis must handle (many GB per node, multi-GB values, millions of keys or things) and the cost goals are in notes/test-scale.md (Scale, Cost goals), not in the spec, since another implementation needs none of them to interoperate. [spec/overview.md, Properties, if they are promises every implementation makes.]
4. **Network metadata**: the old text said a relay hides a connection's address. osis relays pass each side's address to the other (spec/sync-transport.md §3), so spec/sync-hostile.md §2 now says only a transport below osis, such as an anonymity network, hides it. [A relay mode that hides addresses: issues/privacy.md.]
5. **Writers granting**: "a thing's writers may grant roles to it" was dropped as out of date: granting takes admin or the may-grant flag (spec/permissions.md §2).
