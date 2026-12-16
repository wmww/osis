# A blind store learns more than counts and sizes
> Summary: A node keeping things in a blind store sees which of them hang together, can guess addresses, and follows the logs of the actors on their rosters. What should be promised, and whether readers may be hidden from each other, is open.
> Priority: normal
> Tags: tess-call, security, sync, spec

## Question for Tess
One question for this issue, issues/readers-see-readers.md, issues/per-thing-headers.md and issues/privacy.md. For alpha: hold "a blind store learns only counts, sizes and timing" as written, each item below a bug at its cost, or promise less and name what shows? What an actor's log shows is answered: it is fine (spec/sync-judgement.md, Properties).

Found by reading the spec; no model checks what a blind store learns.
- **Things linked at rest.** One blob is wrapped under each kept unit that carries it and stored once, so a store holding several of an account's things reads off which commits touched more than one. Fix: encrypt anew per kept unit, at a storage cost.
- **Logs.** A store follows the log of every actor below each thing it keeps, so for a thing shared with an account it sees who left that account and when its roles changed.
- **Addresses can be guessed.** A unit's address comes from the tid alone, so whoever knows a tid sees who asks for it. Fix: add something a stranger lacks, or state it.
- **Content headers** name every thing and aspect the commit wrote to a reader of any of them (issues/per-thing-headers.md). Role commits write one thing, so they no longer do.
