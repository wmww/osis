# Design principles
> Summary: How osis is designed and tested, beyond CLAUDE.md: the model first, fast by construction, the shape of a design, what users may rely on, how to test, how to rewrite an area.

Most of the fiddly bugs this project has had came from breaking one of these upstream. Apply them before writing code and check them in every review. CLAUDE.md (Antipatterns) holds the general ones and is not repeated here.

**The model comes first.** osis is an abstract model of data (vision/abstract-model.md) and an implementation of it. A major output of the project is the model itself.
- Without offline devices, latency, storage limits and compute, the model would be "create any number of things, attach any data, share them arbitrarily, everyone synced at once". osis stays close to that, simple enough for humans and AIs to understand, and possible to build with good performance.
- "Nothing in the tree calls it" says nothing about whether the model has it.
- When code, tests, spec, apps or API pull apart, ask how each relates to the model, and whether the model itself is inconsistent, lacks what we want, or asks for what cannot be built.
- Changing the model is sometimes the answer. Tess makes that change, in vision/, usually by rethinking the part concerned, never by adding a line to match the code.
- Where the model cannot be built as stated, build something close to it. Do not contort code to satisfy the words of a property whose spirit will plainly change.

**Fast by construction.** The most ergonomic way to build something, from core to app, also performs well. Everything reacts only to what it should, nothing is done twice, and each change does work in proportion to what changed. Fix slowness by design (a memo system used everywhere), never by tweaking hot paths or hiding the slow thing.

**Shape of the design**
- **Principle first.** Every area states, at the top of its note, the one rule it follows, and every other rule there follows from it. Changing a principle is fine, done deliberately and written down.
- **A carve-out is a design smell.** A fix that needs a special case, an exception or a "limit", or that breeds new bugs, usually means the design upstream is unclear or contradictory. If it does not follow from the area's principle, stop and raise the design question. The second fix in one area that random seeds found calls for a study of the area, not a third patch.
- **Cut tentacles.** When an edge case has grown a wing of fixes, replace it with the rule that works, a weaker property stated plainly, or a question for Tess.
- **Rewrite, don't tack on.** A precisely stated design problem beats a hollow finished build.
- **Things are all made of the same stuff.** No kind of thing is permanently distinct, restricted in what may be granted on it or written to it, or fixed in something another thing could change. A concept that does not fit a thing (a key that signs) is a concept of its own. How a thing came to exist is fixed in it and matters to nothing afterwards.
- **One mechanism, used everywhere.** Look for the existing mechanism a new one really is. Don't drive a general one from one feature's needs.
- **No incidental dependence.** Behaviour never depends on which admin came first, arrival order, tid order or which node merged.
- **No designated node.** Nothing depends on a node picked arbitrarily: any node may be gone for good. Waiting for a node that alone holds the power an act needs is fine. Any other wait is a cost: prefer designs where anyone with the data or role can act, and state each remaining wait. Whoever holds more power can do what less power can: a rule needing a writer who is not an admin is a smell.
- **The floor for a hostile writer** (Tess): a writer can harm a thing. What must hold is that an admin can see the harm and revoke the writer, which heals the thing, and that the volume a writer can force on others is bounded (issues/resource-limits.md). Doing better is a goal; falling below is a bug.
- **Revoked is never held** (Tess): once everything has synced, a node that lost a role holds, opens and is served nothing a node that never had that role would not: no data, grants, metadata or encrypted sizes, nor its own writes (losing access deletes by default). It may differ only while a node has not seen the revoke, or a writer or admin has not yet acted. A divergence that seems necessary is a design problem to surface, not a carve-out.
- **An act that cannot be taken back rests on a held fact, never on an absence.** A drop, a delete at stores, a rotation, an `Ok` or "synced" given out: "not held" is judged again when the thing arrives, the act is not.
- **Close leaks; don't shrink them.** Prefer dropping data and fetching it again over keeping markers "to know". A smaller leak is still a leak.
- **No edge cases pushed to apps or tools.** osis never asks an app to work around a limit or cost. If something fails, either that is fine as it is, or it is a bug fixed in osis for every app.
- **A check is not the requirement.** When a tool, policy or lint rules out the clearly better option, question the check and fix it or raise it. Never build a worse workaround to satisfy it.
- **Complete refactors.** A rename or removal reads as if the code was built that way: code, API, CLI, errors, tests, spec, notes, comments. Reviewers grep for remnants.
- **Fix the system, don't work around it.** Use a robust, well-tested system correctly rather than bespoke logic, so whole classes of bugs cannot happen. Where the system falls short, fix or extend it, or split it in two. Two systems are worse than one that covers every case, and far better than one covering half with hand-rolled logic for the rest. Hand-kept derived state has been the main source of bugs (two copies of a rule, a stale cache, a clock read twice): fix such a bug in the structure, not the case. A fault of a shape met before is not fixed again by hand: give it a type the compiler holds (what a party claims and what was checked are two types) or a general checker. Prefer few that rest on the model to many that each guard one past fault.
- **Rare paths may be brute force.** For rare cases accept more download, CPU or refetching for a simple, robust rule.

**Users and options**
- **Properties, stated plainly.** Each spec file states the properties its area gives, in what a user, app developer or other node relies on, ahead of the rules that give them. A property limits what may be built, never describes how, and promises nothing nobody needs.
  - **No "limits".** A fact that makes a property untrue means the property is the weaker one: state that. A bug we will fix is an issue; one we are content not to fix falls inside the property as written. A broken property with no plan to fix it is a big problem: raise it.
- **Options keep their property.** Where users choose between trade-offs, each option keeps its defining property and pays its own cost, stated. Never blend one toward another.
- **Core permits, API and UX nudge.** Core does not judge how osis is used. No arrangement is refused for being unusual, and an app must engage with any state osis allows: it need not show it well, it must not crash or refuse it. The API and apps steer toward what performs better: share a set of things through one thing holding the role; commit per editing pause, not per keystroke; presence as ephemeral writes with an expiry; nest actors where one thing would have thousands of grants.
- **Names carry the meaning.** The default is unnamed; the costly option is named for what it does (`purge_on_replace`).
- **History is verified or absent**, and shown only where retention keeps it.
- **How often is not whether.** A count from tests or the tree ("one world in 6,000 needs it") says how well a sample reaches a case, never that the case may be refused, dropped or left wrong. Tests are not a sample of use: nobody knows how osis will be used.
  - Dropping a case is a call made with Tess on the whole picture, and usually ends in rethinking the property or API so nobody expects the feature. A coordinator working alone may make it, keep moving, and surface it to her.
- **Removing what a user can do is a change to the model**: it goes to Tess before it is built, or is built so that reversing it is cheap and shown to her at once.
- **Forks are permanent.** A fork may stand for good; no rule waits for nodes to agree on it. A node with no side waits only for its own user. Forks get the simplest rule to build.
- **A revoked party reading or acting on new content is a bug** (Tess), however rare or costly to fix: it may wait as an issue, never become part of the design—except where indirect revocation waits on downstream key rotations as `vision/permissions.md` (Indirect revocation) specifies.
- **An arbitrary cap is a bug** (Tess), more so where a hostile party can push toward it: notes/arbitrary-values.md.

**Testing**
- **Tests are designed like the system** (Tess): complete, coherent and correct by design, not a patchwork. No model, simulation, harness or test is owed its existence. Judge them by science: plant faults, measure what each catches uniquely, reason out why, and refactor at whatever scale that calls for.
- **Big random runs finding bugs is a design smell.** A sound design yields a few simple properties that small tests check and that compose without surprises. When a large run finds a bug that small tests and review missed, ask which property was subtle, simplify the design until it is plain, then add the small test.
- **Failures are indicators, not the oracle** (Tess): look for the design problem a run of failures points at. Count bugs, never failing tests. A fix states why the design was broken in a way that holds whether or not the test exists.
- **The smallest test set that gets correctness.** Each test names the property it checks, not the rule that gives it: a test written from a rule passes where the rule is wrong, and about half of past faults were wrong rules. Regularly nuke and rewrite a set of tests around its properties, leaving less code and less runtime.
- **Every check can fail, and runs at every size.** A search that searched nothing and a counter that ran only above some seed count each passed for weeks. Put a known fault back and see it found.
- **A failure on main gets an owner, never a weaker test** (notes/gate.md, Failures).
- **Never pin a seed of a random test.** A bug's reproducer is a new hand-written test with only what triggers it, at seed 0, checked to fail with the fix undone. A shrunk random history is a debugging aid, never the test.
- **Test what users can observe**: reads, promised history, errors, unless an internal invariant is the point. An excuse in an oracle is a carve-out.
- **Make the marginal test cheap.** Test each subsystem mostly with tests of a few to tens of milliseconds that fake the slow parts, and keep a fair set of integration tests for what crosses subsystems. Test at stable boundaries, not where every refactor churns the test.
- **The gate is the tier that counts.** There are no nightly runs: a check is worth gate time or it goes. What cannot run there (a real network, fuzzing) is run by hand or before a release (notes/testing.md), and nothing leans on it meanwhile. A costly debug check is made proportional to change, not moved to a slower tier.
- **Slow tests are fixed, never turned down.** Cutting seeds or sizes ends at low coverage with no time saved. A slow test is almost always built badly: more work than its case needs, setup rebuilt instead of shared, random runs spent where nothing is found, or osis itself at the wrong complexity.
- **Check scaling, not seconds.** Count the work at n and 10n in a fast default test. Wall time on a busy machine tells nothing.
- **Model before building; keep a model only while it earns it.** Model every major design change first: greenfield models are cheap and have found real holes every time. Put in a party that lies and one that holds only part of what it needs, and a variant known to be wrong: a pass shows only what the model could have refused. Then retire the model, or keep it where it is a cheap oracle that still catches things in production code.
- **A coherent design is cheap to check;** a pile of constraints with no principle needs exhaustive testing for ever and still has bugs.

**Rewriting an area**
- **The spec defines the implementation.** Code and tests are disposable: agents can rebuild all of them from it.
- **Writing code is the cheapest part of having code.** Every line is paid for many times over in complexity, bugs and reading. Delete and rewrite wherever the new thing is at all better, smaller or faster, and doubly so for tests.
- Nothing is right because it exists. A rule that stays has its reason documented.
- Improve the code around it as you go: push good decisions outward, never pull in questionable ones.
