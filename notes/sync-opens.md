# Sync: opens
> Summary: Why osis-sync's `opens` module is shaped as it is: an open is judged from the credentials a pair of nodes proved to each other, what they share follows from both sides' statements, and neither is edited by events. What each rule prevents (with the weaker rule that fails), costs, what a peer learns, rejected designs.

The rules: spec/sync-opens.md. What is left: issues/opens-as-a-verdict.md, issues/opens-cost-per-epoch.md, issues/record-own-statements.md. Tess's rethink may replace much of this (issues/keys-permissions-rethink.md): what a design must still do is the table in What the models showed.

**Shape: no open is an object that an exchange made and later events change.** Per peer's record and sharing point P, a side keeps what the peer proved (`proven`) and what it stated. Its open, the shared set and what it serves are functions of those and of what it holds now, judged again whenever an input moves, connected or not.

## Membership as a function
Once both sides kept lists of shared units and changed them on their own events. Every crossing of two such events, on the wire or over a lost connection, was a way to diverge for good. The worst closed a member that had only fallen behind, found it again at the same moment, and skipped a rotation. So now only a change of an input ends a member, and nothing ends at a limit.
- **Shared** is what both sides' statements name (`member_of`).
- **Order**: a side states before it joins, and states an end before it answers a join. So a refusal after that finds nothing shared. One exception is allowed once per member and connection: an answer lost with a connection makes the join cross the restatement.
- **Outdated, not closed**: an open by an old credential stays, and its members are served what supersedes the proven epochs, judged per entry. A position never says what is served: a log is in order of receipt, not of writing, so a limit by position served a removed holder the wrong things. An outdated member counts as caught up, or a pass waiting on it would never end.
- **No self-repair**: nothing compares the two sides. Statements may be repeated and are owed until acknowledged, so a divergence is a bug. The tests look for one at every quiet.

## Opens and statements
- **Sharing points suffice**: every holder of X has its role by a grant on X or X's record grant. So the first sharing point up X's record chain covers X for every holder, and a thing shared with nobody costs no open.
- **What a side states** follows from what it holds and whether the peer names it, never from the peer's class. A page states things as they are when it is sent, not as when the round began.
- **Nothing is shared while an open's listing is under way**, so no join comes before the statement it rests on.
- **A unit that leaves is judged, not only seen.** The step in which it left can be lost in a crash, and the peer would keep this node as a source for good. So a record that still holds a member of a unit synced no more owes the leaving, whenever it is read. The row goes in the same write that makes the record owe it.
- **A statement whose answer was not read is owed again.** The log of held things has no entry for what left, so this is the only trace of it.
- **A thing wanted no more** is told once to each record that was asked. The log cannot show it, so a position is written as the thing goes. Rejected: what each record was told (a row per wanted thing and peer), a mark on every record (a write to each), telling all at every connection.
- **Work follows change**: a digest of P's credentials moves a position, and only records behind that position test again. Only first contact and the first Hit of a connection walk every unit. Rejected: the roster in the digest, as each grant would move every connection.

## The verdict
`judge_open` is the one judgement. An event only adds or removes a proof.
- A proof counts while this side still holds its credential. An open is whole by a proof of the head, and for reading by a read proof of it. Otherwise it serves the union of what supersedes each proven epoch.
- **Served out**: an outdated open closes once everything owed has been served. It opens again with no exchange when what it serves moves or the role comes back.
- **What each gets**: a removed holder, its removal's rotation with the certificates it needs, and nothing after. A reader left behind catches up by its epochs. One left out of a rotation gets the grant or re-seal that boxes it.
- **A node that cannot judge** whether P is a sharing point (it holds no record, or a stub it cannot open) treats it as one. The price is an open that may be refused.

## Why a record keeps what it keeps
Only what the peer told, which this side cannot derive:
- **Proofs.** One dropped by the peer still counts here, as it could have kept it. But the peer then shows that credential as new, and this side proves it again. Without that, a claim key that went and came back is never proven again, and the open stays one-sided. The old proof stays until the new one is answered, or the open would close in between.
- **A whole filter shows no change**, since it carries everything. Only additions do, and they are owed by the record: lost with a connection they would be lost for good.
- **The peer's head move**: nothing of one's own moves with it, so it is kept until the head has been heard and tested.
- **The head is asked for only where something says it may be new.** A Head names P, so asking always would tell every peer what this node follows.
- **A claim key's proof** names the head it was bound to, so a head that moves away and back loses nothing.

## One connection, one record per pair
When two connections meet, a fixed order picks one, and each end drops the other record by itself. An exchange about it could be cut half done.
- A record is stored before the answer that names it goes, and changes are written at the end of the step. A record restored from before something its peer relies on counts as lost, a first contact.
- Filters leave memory with the connection. Past `RECORD_BUDGET` the least recently used record goes, which strangers can abuse (issues/resource-limits.md).

## Peers to wait for
`Opens::wait_for` is the one rule for acts that wait until no peer could still take or tell something (leaving, dropping, a pass with no source). A peer counts if it has the unit open, if its record holds the unit, or if it may hold it by its proven role and has not yet acknowledged this side's credentials. So a stranger never counts, and an account with one node acts at once.

## Costs
- A record holds at most one proof per credential this side shows or tests, whatever the peer does.
- Two holders of e epochs exchange 4e Hits at first contact.
- A reconnect costs what changed, an idle one nothing. First contact lists the smaller set.
- A source's open toward a peer that stopped following P stays, outdated again at each rotation: one statement each time.
- A hostile peer can make this side answer Hits and list units again, as any holder of a credential can.

## What a peer learns
- A peer may state an open that does not exist, so "open at both sides" saves messages to honest peers and withholds nothing from a hostile one. A removed holder that kept its secret is told of each head move, and is served what supersedes its epochs, never more.
- A one-sided open tells the side keeping it nothing.
- A blind store judges every side's head and cannot tell a peer's role.

## What the models showed
Each weaker rule fails in a TLC model (retired, at `5ddcce8e71` under core/test/tla/opens/). Each has a test in core/sync/tests/it/opens.rs that fails without the rule.

| Weaker rule | What fails |
|---|---|
| A peer's close closes this side's open | crossing an open statement, both ends closed for good |
| A head move told only where no open is held | a holder served out, then granted again, is behind its reopened outdated open, hears nothing and never asks |
| No head move told where the peer states P closed | a reader that stopped following P and follows it again is refused for good by a claim at the old head |
| A head move, a statement or the additions after a whole filter owed by the connection | lost with it |
| A proof stands whatever the peer's filter adds | the claimant's open stays one-sided for good |
| Told of a head move, no Head is asked where no open is held | a reader behind a source with none of its epochs never asks |
| The peer's head move kept by the connection, or only until the Head is answered | lost before the claim at the new head is tested |
| Any proven credential of the head serves every unit whole | a reader lowered to sync is served as a reader |
| A read proof alone decides what is served | a reader lowered to sync is never served whole |
| "Served out" remembered by the heads alone | a second proof after it is never served |
| A proof counts after its credential is dropped | a tester opens by something it no longer holds |

Earlier controls, for membership: following the cursor while outdated, a limit by position, no entry that boxes a holder granted again, no second join when told outdated again, closing a removed holder before it was served, never closing, acting before stating, no resend.

Never modelled: forks, blind stores, false positives in filters, listing, several sharing points, hostile peers, a crash between a record's write and its acknowledgement.

## Rejected
- **One credential per level**, replaced in place: each further class needs another rule for what replaces what.
- **Proofs kept past the credential**: a trace of a secret the node dropped.
- **A credential shown anew only marked**: the holder still thinks its open whole, and after a lost connection has nothing to prove itself by.
- **Head answered by this side's open alone**: tells a peer that closed every head move for as long as the record lasts.
- **An idle outdated open kept for good**: it holds a connection up and counts for waiting.
- **A head move owed until the peer asks**: a peer that does not follow P never asks, so it would be told at every connection.
- **The head pushed as state**: a head per sharing point to everyone who ever asked.
- **Stating everything again when a position is not held**: one lost answer makes every member leave and join, or lists every open again.
- **Members as negotiated state**, with a digest to repair differences.
