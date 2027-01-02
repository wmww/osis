# Design principles
> Summary: How osis is designed and tested, beyond CLAUDE.md: the model first, fast by construction, the shape of a design, what users may rely on, how to test, how to rewrite an area.

Apply these before writing code, and check them in every review. CLAUDE.md (Antipatterns) holds the general ones and is not repeated here.

**The model comes first.** osis is an abstract model of data (vision/abstract-model.md) and an implementation of it, and the model is itself a major output of the project.
- Without offline devices, latency, storage limits and compute, the model would be "create any number of things, attach any data, share them arbitrarily, everyone synced at once". osis stays close to that, simple enough for humans and AIs to understand, and possible to build with good performance.
- When code, tests, spec, apps or API pull apart, ask how each relates to the model, and whether the model itself is inconsistent, lacks what we want, or asks for what cannot be built. That nothing in the tree calls something says nothing about whether the model has it.
- Only Tess changes the model, in vision/, usually by rethinking the part concerned. Where it cannot be built as stated, build something close to it, and do not contort code to satisfy the words of a property whose spirit will plainly change.

**Fast by construction.** The most ergonomic way to build something, from core to app, also performs well. Everything reacts only to what it should, nothing is done twice, and each change does work in proportion to what changed. Fix slowness by design (a memo system used everywhere), never by tweaking hot paths or hiding the slow thing.

**Shape of the design**
- **Principle first.** Every area states, at the top of its note, the one rule it follows, and every other rule there follows from it. Changing that rule is fine, done deliberately and written down.
- **A carve-out is a design smell.** A fix that needs a special case, or that breeds new bugs, usually means that the design upstream is unclear or contradictory. Stop and raise the design question. The second fix in one area that random seeds found calls for a study of the area, not a third patch. Where an edge case has grown a wing of fixes, replace them by the rule that works, a weaker property stated plainly, or a question for Tess.
- **Things are all made of the same stuff.** No kind of thing is permanently distinct, restricted in what may be granted on it or written to it, or fixed in something another thing could change. A concept that does not fit a thing (a key that signs) is a concept of its own. How a thing came to exist is fixed in it and matters to nothing afterwards.
- **One mechanism, used everywhere.** Look for the existing mechanism a new one really is, and use a robust one correctly rather than bespoke logic beside it. Where it falls short, extend it, or split it in two: two systems are worse than one that covers every case, and far better than one covering half with hand-rolled logic for the rest. Don't drive a general one from one feature's needs.
- **Derived state kept by hand** has been the main source of bugs (two copies of a rule, a stale cache, a clock read twice). Mend such a bug in the structure. A fault of a shape met before gets a type the compiler holds (what a party claims and what was checked are two types) or a general checker. Prefer a few that rest on the model to many that each guard one past fault.
- **No incidental dependence.** Behaviour never depends on which admin came first, arrival order, tid order or which node merged.
- **No designated node.** Nothing depends on a node picked arbitrarily: any node may be gone for good. Waiting for a node that alone holds the power an act needs is fine. Any other wait is a cost: prefer designs where anyone with the data or role can act, and state each remaining wait. Whoever holds more power can do what less power can, so a rule needing a writer who is not an admin is a smell.
- **The floor for a hostile writer** (Tess): a writer can harm a thing. What must hold is that an admin can see the harm and revoke the writer, which heals the thing, and that the volume a writer can force on others is bounded (issues/resource-limits.md). Doing better is a goal; falling below is a bug.
- **Revoked is never held** (Tess): once everything has synced, a node that lost a role holds, opens and is served nothing a node that never had that role would not: no data, grants, metadata or encrypted sizes, nor its own writes (losing access deletes by default). It may differ only while a node has not seen the revoke, or a writer or admin has not yet acted. A divergence that seems necessary is a design problem to surface.
- **An act that cannot be taken back rests on a held fact, never on an absence.** A drop, a delete at stores, a rotation, an `Ok` or "synced" given out: "not held" is judged again when the thing arrives, the act is not.
- **Close leaks; don't shrink them.** Prefer dropping data and fetching it again over keeping markers "to know".
- **No edge cases pushed to apps or tools.** osis never asks an app to work around a limit or cost. If something fails, either that is fine as it is, or it is a bug fixed in osis for every app.
- **A check is not the requirement.** When a tool, policy or lint rules out the clearly better option, fix the check or raise it, and never build a worse workaround to satisfy it.
- **Rare paths may be brute force.** For rare cases accept more download, CPU or refetching for a simple, robust rule.

**Users and options**
- **Properties, stated plainly.** Each spec file states the properties its area gives, in what a user, app developer or other node relies on, ahead of the rules that give them. A property limits what may be built, never describes how, and promises nothing nobody needs.
  - **No "limits".** A fact that makes a property untrue means the property is the weaker one: state that. A bug we will fix is an issue; one we are content not to fix falls inside the property as written. A broken property with no plan to fix it is a big problem: raise it.
- **Options keep their property.** Where users choose between trade-offs, each option keeps its defining property and pays its own cost, stated. Never blend one toward another.
- **Core permits, API and UX nudge.** No arrangement is refused for being unusual, and an app must engage with any state osis allows: it need not show it well, it must not crash or refuse it. The API and apps steer toward what performs better: share a set of things through one thing holding the role; commit per editing pause, not per keystroke; presence as ephemeral writes with an expiry; nest actors where one thing would have thousands of grants.
- **The default is unnamed**, and the costly option is named for what it does (`purge_on_replace`).
- **History is verified or absent**, and shown only where retention keeps it.
- **How often is not whether.** A count from tests or the tree ("one world in 6,000 needs it") says how well a sample reaches a case, never that the case may be refused, dropped or left wrong: nobody knows how osis will be used. Dropping a case is a call made with Tess on the whole picture, and usually ends in rethinking the property so that nobody expects the feature. A coordinator working alone may make it and surface it to her.
- **Removing what a user can do is a change to the model**: it goes to Tess before it is built, or is built so that reversing it is cheap and shown to her at once.
- **Forks are permanent.** No rule waits for nodes to agree on one, and a node with no side waits only for its own user. Forks get the simplest rule to build.
- **A revoked party reading or acting on new content is a bug** (Tess), however rare or costly to fix. It may wait as an issue, never become part of the design, except where indirect revocation waits on downstream key rotations as `vision/permissions.md` (Indirect revocation) specifies.
- **An arbitrary cap is a bug** (Tess), more so where a hostile party can push toward it: notes/arbitrary-values.md.

**Testing** (how it is done: notes/testing.md, notes/test-design.md)
- **Tests are designed like the system** (Tess): complete, coherent and correct by design. No model, simulation, harness or test is owed its existence. Judge them by science: plant faults, measure what each catches alone, reason out why.
- **Failures are indicators, not the oracle** (Tess): look for the design problem that a run of failures points at, and count bugs, never failing tests. A fix states why the design was broken in a way that holds whether or not the test exists.
- **Big random runs finding bugs is a design smell.** A sound design yields a few simple properties that small tests check and that compose without surprises. When a large run finds what small tests and review missed, ask which property was subtle, simplify the design until it is plain, then add the small test.
- **The smallest test set that gets correctness.** Each test names the property it checks, not the rule that gives it: a test written from a rule passes where the rule is wrong, and about half of past faults were wrong rules. Test what users can observe, at a boundary that survives a refactor. An excuse in an oracle is a carve-out.
- **Every check can fail, and runs at every size.** A search that searched nothing and a counter that ran only above some seed count each passed for weeks. Put a known fault back and see it found.
- **Never pin a seed of a random test.** A bug's reproducer is a new hand-written test with only what triggers it, at seed 0, checked to fail with the fix undone.
- **Make the marginal test cheap.** Most tests take a few to tens of milliseconds and fake the slow parts, and a fair set of integration tests covers what crosses subsystems. A slow test is fixed, never turned down to fewer seeds or sizes: it does more work than its case needs, builds setup it could share, runs at random where nothing is found, or shows that osis itself has the wrong complexity.
- **The gate is the tier that counts.** There are no nightly runs: a check is worth gate time or it goes. What cannot run there (a real network, fuzzing) is run by hand or before a release, and nothing leans on it meanwhile.
- **Check scaling, not seconds.** Count the work at n and 10n in a fast default test. Wall time on a busy machine tells nothing.
- **Model before building; keep a model only while it earns it.** Model every major design change first: greenfield models are cheap and have found real holes every time. Put in a party that lies and one that holds only part of what it needs, and a variant known to be wrong: a pass shows only what the model could have refused. Then retire the model, or keep it where it is a cheap oracle that still catches things in production code.

**Rewriting an area**
- **The spec defines the implementation.** Code and tests are disposable: agents can rebuild all of them from it, and every line kept is paid for many times over in complexity, bugs and reading. Delete and rewrite wherever the new thing is at all better, smaller or faster, and doubly so for tests.
- Nothing is right because it exists. A rule that stays has its reason documented.
- **Complete refactors.** A rename or removal reads as if the code was built that way: code, API, CLI, errors, tests, spec, notes, comments.
- Improve the code around it as you go: push good decisions outward, never pull in questionable ones.
