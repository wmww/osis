---------------------------- MODULE OpensRestore ----------------------------
(* issues/record-own-statements.md, the proofs half: what a side owes a record
   whose peer's position is past the one it holds. One sharing point, a shower
   S and a tester B, the credentials Creds. Each keeps a record: its copy of
   the proofs, the peer's open statement, its own statement as acknowledged,
   its position and the peer's latest. B's record also holds its copy of S's
   filter and what it tested against it.
   S comes to show a credential (an addition, owed until acknowledged); B may
   drop a credential and hold it again. A connection may be lost with all in
   flight; either record may be backed up and restored (the connection lost
   with it).
   A position counts the writes a peer's message makes: its statement written
   and, under CountProofs, a proof added at a Hit accepted; each answer carries
   it. At a take each side gives its position and the latest the peer gave it:
   a position named past the record's is a record lost (both start over); a
   side whose peer's position is past the one it holds owes everything again
   (Owes): its statement, and every test and addition; the peer drops that
   side's statement.
   Checked at rest: both hold a proof of each credential shown and held, and
   each holds the other's statement as it is (Good). *)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS Creds, MaxDrop, MaxLoss, MaxRestore,
          Who,           \* whose record is backed up and restored: "S" | "B"
          Owes,          \* TRUE: a side behind its peer's position owes its statement again, and the peer drops the one it holds
          OwesTests,     \* TRUE: ... and its tests and additions
          WholeTests,    \* TRUE: a whole filter answering additions on a generation this side's copy lacks is tested whole
          CountProofs    \* TRUE: a proof added at a Hit accepted moves the position, given in the answer

VARIABLES shown, held,          \* the credentials S shows; those B holds
          recS, recB,           \* the records
          bkS, bkB,             \* a backup of each (None: none)
          toS, toB,             \* the connection: messages in flight
          hit, said,            \* connection-lived: B's Hit in flight; who has a statement in flight
          drops, losses, restores

vars == <<shown, held, recS, recB, bkS, bkB, toS, toB, hit, said, drops, losses, restores>>
None == <<>>

\* prov: proofs held; peer: the peer's statement written; acked: own statement the peer acknowledged
\* ("none": owed whatever it is); pos, ppos: own position, the peer's latest given.
\* S: adds: credentials whose addition the peer has not acknowledged; fack: those B acknowledged.
\* B: filt: its copy of S's filter; tested: credentials tested against it since their entry came.
Fresh == [prov |-> {}, peer |-> "closed", acked |-> "closed", pos |-> 0, ppos |-> 0, adds |-> {}, fack |-> {}, filt |-> {}, tested |-> {}]

V(r, have) == IF r.prov \cap have # {} THEN "open" ELSE "closed"
VS == V(recS, shown)
VB == V(recB, held)

Init == /\ shown = {} /\ held = Creds
        /\ recS = Fresh /\ recB = Fresh /\ bkS = None /\ bkB = None
        /\ toS = <<>> /\ toB = <<>> /\ hit = {} /\ said = {}
        /\ drops = 0 /\ losses = 0 /\ restores = 0

\* ---- what each node's user does ----
Show == \E c \in Creds \ shown :
          /\ shown' = shown \cup {c} /\ recS' = [recS EXCEPT !.adds = @ \cup {c}]
          /\ UNCHANGED <<held, recB, bkS, bkB, toS, toB, hit, said, drops, losses, restores>>
\* B drops a credential (its proof goes), or holds one again (tested again)
Drop == /\ drops < MaxDrop
        /\ \E c \in held :
             /\ held' = held \ {c} /\ recB' = [recB EXCEPT !.prov = @ \ {c}, !.tested = @ \ {c}]
        /\ drops' = drops + 1
        /\ UNCHANGED <<shown, recS, bkS, bkB, toS, toB, hit, said, losses, restores>>
Hold == /\ \E c \in Creds \ held : held' = held \cup {c}
        /\ UNCHANGED <<shown, recS, recB, bkS, bkB, toS, toB, hit, said, drops, losses, restores>>

\* ---- a take: the connection starts, each side giving its position and the peer's latest ----
\* a position named past the record's: the record is older than its peer was told (restored)
Lost(s, b) == b.ppos > s.pos \/ s.ppos > b.pos
\* x is behind y's record: it missed an answer, or was restored from before it
Behind(x, y) == Owes /\ x.ppos < y.pos
TakeS(s, b) == LET s1 == IF Behind(s, b) THEN [s EXCEPT !.acked = "none", !.adds = IF OwesTests THEN shown ELSE @, !.ppos = b.pos] ELSE s
               IN  IF Behind(b, s) THEN [s1 EXCEPT !.peer = "closed"] ELSE s1
\* S's additions on a generation B's copy lacks are answered by a whole filter: it shows
\* everything and no new entry, so nothing is tested anew by it but under WholeTests
TakeB(s, b) == LET b0 == IF s.fack \subseteq b.filt THEN b ELSE [b EXCEPT !.filt = shown, !.tested = IF WholeTests THEN {} ELSE @]
                   b1 == IF Behind(b, s) THEN [b0 EXCEPT !.acked = "none", !.tested = IF OwesTests THEN {} ELSE @, !.ppos = s.pos] ELSE b0
               IN  IF Behind(s, b) THEN [b1 EXCEPT !.peer = "closed"] ELSE b1
Take(s, b) == /\ toS' = <<>> /\ toB' = <<>> /\ hit' = {} /\ said' = {}
              /\ IF Lost(s, b)
                 THEN recS' = [Fresh EXCEPT !.adds = shown] /\ recB' = Fresh
                 ELSE recS' = TakeS(s, b) /\ recB' = TakeB(s, b)

Loss == /\ losses < MaxLoss /\ losses' = losses + 1
        /\ Take(recS, recB)
        /\ UNCHANGED <<shown, held, bkS, bkB, drops, restores>>
BackupS == /\ Who = "S" /\ bkS = None /\ bkS' = recS
           /\ UNCHANGED <<shown, held, recS, recB, bkB, toS, toB, hit, said, drops, losses, restores>>
BackupB == /\ Who = "B" /\ bkB = None /\ bkB' = recB
           /\ UNCHANGED <<shown, held, recS, recB, bkS, toS, toB, hit, said, drops, losses, restores>>
\* a restored record judges again on what its node holds now
RestoreS == /\ bkS # None /\ restores < MaxRestore /\ restores' = restores + 1
            /\ Take([bkS EXCEPT !.prov = @ \cap shown, !.adds = shown \ bkS.fack], recB)   \* what it shows unacknowledged goes again
            /\ UNCHANGED <<shown, held, bkS, bkB, drops, losses>>
RestoreB == /\ bkB # None /\ restores < MaxRestore /\ restores' = restores + 1
            /\ Take(recS, [bkB EXCEPT !.prov = @ \cap held, !.tested = @ \cap held])
            /\ UNCHANGED <<shown, held, bkS, bkB, drops, losses>>
Env == Show \/ Drop \/ Hold \/ Loss \/ BackupS \/ BackupB \/ RestoreS \/ RestoreB

\* ---- the filter: S's additions, owed until acknowledged ----
\* one generation unacknowledged at a time (spec/sync-opens.md §5 Filter): bounds the queues
SendAdd == /\ recS.adds # {} /\ ~\E i \in 1..Len(toB) : toB[i].t = "add"
           /\ ~\E i \in 1..Len(toS) : toS[i].t = "addack"
           /\ toB' = Append(toB, [t |-> "add", cs |-> recS.adds])
           /\ UNCHANGED <<shown, held, recS, recB, bkS, bkB, toS, hit, said, drops, losses, restores>>
\* ---- tests: B tests each held credential not proven and not tested, against its copy ----
Test == /\ hit = {}
        /\ \E c \in held \ (recB.prov \cup recB.tested) :
             IF c \in recB.filt
             THEN /\ toS' = Append(toS, [t |-> "hit", c |-> c]) /\ hit' = {c} /\ UNCHANGED recB
             ELSE /\ recB' = [recB EXCEPT !.tested = @ \cup {c}] /\ UNCHANGED <<toS, hit>>
        /\ UNCHANGED <<shown, held, recS, bkS, bkB, toB, said, drops, losses, restores>>
\* ---- statements: each side states its verdict where it is not the one acknowledged ----
StateS == /\ recS.acked # VS /\ "S" \notin said
          /\ toB' = Append(toB, [t |-> "open", v |-> VS]) /\ said' = said \cup {"S"}
          /\ UNCHANGED <<shown, held, recS, recB, bkS, bkB, toS, hit, drops, losses, restores>>
StateB == /\ recB.acked # VB /\ "B" \notin said
          /\ toS' = Append(toS, [t |-> "open", v |-> VB]) /\ said' = said \cup {"B"}
          /\ UNCHANGED <<shown, held, recS, recB, bkS, bkB, toB, hit, drops, losses, restores>>

RecvS == /\ toS # <<>> /\ toS' = Tail(toS)
         /\ LET m == Head(toS) IN
            CASE m.t = "hit" ->
                   LET ok == m.c \in shown
                       pos == IF ok /\ CountProofs /\ m.c \notin recS.prov THEN recS.pos + 1 ELSE recS.pos IN
                   /\ recS' = [recS EXCEPT !.prov = IF ok THEN @ \cup {m.c} ELSE @, !.pos = pos]
                   /\ toB' = Append(toB, [t |-> "ans", c |-> m.c, ok |-> ok, pos |-> pos])
                   /\ UNCHANGED said
              [] m.t = "open" ->
                   /\ recS' = [recS EXCEPT !.peer = m.v, !.pos = @ + 1]
                   /\ toB' = Append(toB, [t |-> "ack", v |-> m.v, pos |-> recS.pos + 1])
                   /\ UNCHANGED said
              [] m.t = "ack" ->
                   /\ recS' = [recS EXCEPT !.acked = m.v, !.ppos = m.pos]
                   /\ said' = said \ {"S"} /\ UNCHANGED toB
              [] m.t = "addack" ->
                   /\ recS' = [recS EXCEPT !.adds = @ \ m.cs, !.fack = @ \cup m.cs]
                   /\ UNCHANGED <<toB, said>>
         /\ UNCHANGED <<shown, held, recB, bkS, bkB, hit, drops, losses, restores>>
RecvB == /\ toB # <<>> /\ toB' = Tail(toB)
         /\ LET m == Head(toB) IN
            CASE m.t = "add" ->      \* new entries: their credentials are tested anew
                   /\ recB' = [recB EXCEPT !.filt = @ \cup m.cs, !.tested = @ \ m.cs]
                   /\ toS' = Append(toS, [t |-> "addack", cs |-> m.cs])
                   /\ UNCHANGED <<hit, said>>
              [] m.t = "ans" ->
                   /\ recB' = [recB EXCEPT !.prov = IF m.ok /\ m.c \in held THEN @ \cup {m.c} ELSE @ \ {m.c},
                                           !.tested = @ \cup ({m.c} \cap held), !.ppos = m.pos]
                   /\ hit' = {} /\ UNCHANGED <<toS, said>>
              [] m.t = "open" ->
                   /\ recB' = [recB EXCEPT !.peer = m.v, !.pos = @ + 1]
                   /\ toS' = Append(toS, [t |-> "ack", v |-> m.v, pos |-> recB.pos + 1])
                   /\ UNCHANGED <<hit, said>>
              [] m.t = "ack" ->
                   /\ recB' = [recB EXCEPT !.acked = m.v, !.ppos = m.pos]
                   /\ said' = said \ {"B"} /\ UNCHANGED <<toS, hit>>
         /\ UNCHANGED <<shown, held, recS, bkS, bkB, drops, losses, restores>>

Proto == SendAdd \/ Test \/ StateS \/ StateB \/ RecvS \/ RecvB
Next == Env \/ Proto
Spec == Init /\ [][Next]_vars /\ WF_vars(Proto)

Quiet == ~ENABLED Proto
Good == Quiet => /\ \A c \in shown \cap held : c \in recS.prov /\ c \in recB.prov
                 /\ recS.peer = VB /\ recB.peer = VS
=============================================================================
