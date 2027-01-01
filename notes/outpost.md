# Outpost
> Summary: Outpost, a design under discussion with Tess, nothing built: a program exposing machines (boxes) as osis data, requests and runs.

For agent orchestration over osis, and any remote control of machines.

## Principles
- **One writer per thing.** Outpost writes everything a box shows. Others fire requests at the box's console.
- **A box is a security context.** Everyone who may command a box sees all of it. Finer separation means more boxes, never permissions inside one: with arbitrary commands, hiding anything is obscurity.
- **Requests are signals, results are things.** One mechanism for every request kind: new features add request kinds and result types, never a new path.

## Data model
One running outpost (`osis-outpost`) runs one or more boxes under one osis identity. Per box one context thing, whose readers are everyone who may see the box; outpost is its admin. In it:
- **The box thing**: `specs`, durable, and `vitals` (load, free RAM and disk), ephemeral, rewritten before it expires. Vitals present means the box is up.
- **The console**, on which the box's commanders hold write and nothing else. Its one aspect is the request signal, durable, so a request fired while the box is offline waits: `exec` (a command line, run by bash), `input` (bytes to a run's stdin), `cancel`. The last two name the `exec` request, not the run, so they can be fired before it is taken.
- **Runs**: one thing per taken request, named by its commit ID, written by outpost only: the request, its sender, state as a value (running, exited with a code, killed, refused with a reason, lost), output as a durable signal, one fire per chunk.

## Request lifecycle
- **Take once.** Outpost takes a request by writing its run in one commit before starting anything. A request is taken iff a run names it. After a restart a run still `running` with no process becomes `lost`; a request is never run twice.
- **Staleness is expiry.** Every request expires, so one delivered late does not run late. A run outlives its request's expiry, so a late duplicate is either still named by its run or already expired.
- **Edits and removals act only while queued.** Ending a running command is a `cancel`.
- **Every request is answered**: not allowed, expired at take or malformed is a run in state `refused`.
- **Order.** A sender's requests are taken in their order; `input` waits until its `exec` is taken, and is dropped with the run's end.

## Open
How outpost reaches osis (a client of the local daemon with an actor of its own, or its own store); whether write on the console is grant enough; how a queued request is removed; output's chunk size, and whether live output also goes ephemeral. Model the lifecycle before building.
