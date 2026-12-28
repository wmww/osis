# Outpost
> Summary: Outpost, a design under discussion with Tess, nothing built: a program exposing machines (boxes) as osis data, requests and runs.

Part of moving agent orchestration onto osis; useful for any remote control of machines. The aim is to expose the needed functionality, with tooling later.

## Principles
- **One writer per thing.** Outpost writes everything a box shows. Others write nothing of it; they fire requests at the box's console.
- **A box is a security context.** Everyone who may command a box sees all of it. Finer separation means more boxes, never permissions inside one: with arbitrary commands, hiding anything is obscurity.
- **Requests are signals, results are things.** A request is a fire with a verified sender, on the one thing others write; what comes of it is a run, outpost's own thing.
- **One mechanism for every request kind.** New features add request kinds and result types, never a new path.

## Terms
- **outpost**: the program (binary `osis-outpost`). One running outpost runs one or more boxes under one osis identity; splitting trust means separate outposts.
- **box**: a place commands run. Its **backend** says how commands reach it; v1 has only `local`.
- **console**: the one thing of a box others write.
- **request**: a fire on a console: `exec` (a command line, run by bash), `input` (bytes to a run's stdin), `cancel` (end a run). First-class tools (repos, worktrees, agents) come later as more kinds.
- **run**: what outpost makes of a request it takes: the request, its sender, state and output. Named by its request's commit ID.
- **specs** (hostname, OS, CPUs, RAM, disk) and **vitals** (load, free RAM and disk) of a box.

## Data model
One context thing per box, whose readers are everyone who may see the box; outpost is its admin. In it:
- **The box thing**: `specs`, durable, and `vitals`, ephemeral and renewed (`osis::KeepAlive`). Vitals present means the box is up.
- **The console**, on which the box's commanders hold write and nothing else. Its one aspect is the request signal, durable, so a request fired while the box is offline waits.
- **Runs**: one thing per taken request, written by outpost only, held by the context thing's `holds.0`. State as a value (running, exited with a code, killed, refused with a reason, lost); output as a durable signal, one fire per chunk.

`input` and `cancel` name the `exec` request, not the run, so they can be fired before it is taken.

## Request lifecycle
- **Take once.** Outpost takes a request by writing its run (`running`, or `refused`) in one commit before starting anything. A request is taken iff a run names it. After a restart a run still `running` with no process becomes `lost`; a request is never run twice.
- **Staleness is expiry.** Every request expires, by the schema's default or its sender's word. So a request delivered late does not run late, and outpost needs no limit of its own.
- **Edits and removals act only while queued.** Outpost reads the newest version at take time. Ending a running command is a `cancel`.
- **Every request is answered**: not allowed, expired at take or malformed is a run in state `refused`.
- **Order.** Outpost takes a sender's requests in their order; `input` waits until its `exec` is taken, and is dropped with the run's end.
- Runs, output and requests each need a default time to be kept. A run outlives its request's expiry, so a late duplicate is either still named by its run or already expired.

## Open
- How outpost reaches osis: a client of the local daemon with its own client's thing (notes/client-port.md), or its own store.
- Who may fire what: write on the console is the only grant. Rules per sender on top, or more boxes?
- Removing a queued request: a purge by its sender, or an edit to a withdrawn form.
- Output: chunk size and flush interval; whether live output should also go ephemeral for low-latency tailing. Defaults for how long things are kept.
- Model the lifecycle (take once, edits only while queued, expiry, restart) before building.
