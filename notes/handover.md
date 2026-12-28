# Handover to Plumb
> Summary: From Grommet: where main stands, what fails, what waits on Tess, what is parked where, and what to mind when replacing permissions units and paths. Empty it into the notes where it belongs, then delete it.

## Main
- The gate passed on c4268fb85c; after it only texts changed. Nothing of mine is on a branch, no agent of mine runs.
- **Built**: open grants for actors (permissions units); revokes judged by what stands (spec/validity.md §1); vouches in place of addenda, and a party of a fork giving way by `choose_side`; a sealing commit names what its author held of the actors (spec/commits.md §2, notes/studies/seal-basis.md); one store file; vision's crypto whole; vision's words in code and texts.
- **Gone**: grants with an end, addenda, re-grants, mintings, the old role walk, a third of tools/ and of the models.
- spec/ was rewritten short, each file read by a second reader who wrote down what the first had lost. The judging was written a second time from the text alone and agreed with roles-model.

## Known faults
- Critical: issues/store-serves-by-no-side.md, waits on Tess.
- Tests ignored on an issue: `git grep 'ignore = "issues/'`. The honest story among them is issues/stranded-in-two-histories.md: one pass answers both "heard all" and "nobody can give me the key", and wants a rule of its own.
- The leak of a key where things read each other in a loop: issues/left-out-actor-sealed-to-an-old-key.md. Three designs were tried and dropped; read the study before a fourth.
- What a hostile party can make others hold: issues/resource-limits.md.
- No test is known to fail at random. Two might: `two_bends_plain` near its bound, and the world driver where pending nodes choose sides.

## Waiting on Tess
Put to her, not answered: notes/priorities.md, Waiting on Tess, 1, and four items of the public API that no app uses: `WeakOsis`, the six cases of `DerivedFrom` as one, `history_holds_targets`, and the filters `in_effect` and `authors` of listing commits. Nothing of these is built.

From her, about how to work: notes/agents/coordinator.md has it (simple before complete, invent nothing, forks are no open problem). Testing apps by hand and product faults are not the focus now.

## Parked
Bundles in /home/ai, each restored by `git fetch FILE 'refs/heads/*:refs/heads/old/*'`: osis-old-branches (the state before this work), osis-old-study-branches, and osis-old-branches-2, which has `exact-sides` (sides of a fork asked one by one, with a bound) and `keys-fixes-told` (the names of left out keys, built and wrong).

## If permissions units and paths are replaced
- **core/perm** is compared with roles-model after every update (core/perm/tests/it/paths/live.rs). Keep such an oracle for whatever comes: each fault of the last days was found by it, by a second implementation, or by a stranger, none by the first tests.
- **What could have applied** (spec/validity.md §1.9) decides what a node takes, follows and hands on. It is what lets a revoke land that rests on something fallen since. A rule that refuses more loses honest revokes; one that refuses less lets strangers push.
- **Test what comes after**, not only the moment a made-up act arrives. The first rule for trust passed a million worlds and failed on the next honest act.
- **A model at rest hides endless rounds.** The names of left out keys were right in the model and rotated for ever in the engine, where writers learn one step at a time.
- **core/keys**: a key is frozen while a commit of it pends, and that keeps a withheld part from giving a key to anybody. What goes as spent is judged on some side of a fork. Both lean on grants being open.
- **core/engine**: permissions units are made in `closure/units.rs`, peers get their roles in `sync/peers.rs`. The end of a transaction runs in an order kept by hand (issues/verdict-remnants.md): a new kind of fact has to find its place there. What nobody has read whole: issues/core-structure.md.
- **core/sync**: a unit that counts for nothing toward a peer (spec/sync-opens.md §4 Answering) holds up no pass. Whatever carries an actor's keys needs the same, or a stranger stalls everybody. A node knows what a peer holds by that peer's own log alone.
- **Sizes**: a signature is 3.3 KB. notes/thing-cost.md has what each act costs; issues/signature-cost.md what could be saved, the first two cheaply.
