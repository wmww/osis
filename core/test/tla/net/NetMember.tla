---- MODULE NetMember ----
(* Membership and outdating as functions (notes/opens-design.md): one unit S between server A and
   requester B on one connection that may drop and come back with the pair's record.
   - Each side states its own naming of S (A: "no" or "read"; B: "no", "stub" or "read") and the
     other keeps the latest statement it read (its replica). S is shared at a side exactly while
     its own naming and the replica both hold S: a function, never negotiated. A statement counts
     as told once the peer acknowledged it; one not acknowledged when the connection drops is
     sent again on the next (resend past the acknowledged position).
   - A side states each change of its naming in the step that makes it (a change and back
     before the statement would leave the peer's join counted at one side alone), and states
     any change before it acts on anything more: B joins S only once its naming is
     told, A reads B's next message only once its own naming is told. So a refusal of a join
     reaches B only after the statement that ended S there: B never acts on one (NoRefusal).
   - The world writes S's entries in write order (`hist`); A logs them in any order (its receipt
     order: a fill newest first, several sources), so a position in A's log says nothing of when
     an entry was written.
   - B is outdated at A once A holds the rotation removing it, until B holds a credential of the
     head again. Outdated, A serves B only the superseding entries of B's epoch: the rotation and the
     certificate entries ranked at B's epoch (EntryRule; FALSE: the position rule, served
     everything up to the highest position of such an entry), and once B proved its claim key at
     A's head (a regrant boxing B, logged at A: `cred` "claim"), the entries boxing B (ClaimServe).
     B takes its new epoch from such a box, and then proves a credential of the head (`cred`
     "head"): whole again. A tells B it is outdated before any later stream message, and again when
     what it serves widens (B's claim proven); B's position stands where it was told (never
     passing it) until told whole again, and then B joins again from there. Standing, B still
     joins from where it stands (OutdatedJoin), and joins again from there when told outdated again
     (WidenRejoin); such a join moves nothing of where it stands.
   - A stream message carries a cursor: A's stream moves on past events it does not serve (the
     cursor of other members), so a requester following the cursor would skip them.
   - B widening from stub to read joins from the start; B dropping S forgets what it held.
   - B removed (no role here: no box at A), outdated and served everything A serves it: A closes
     the open (DoneClose), its credential opening nothing more until B proves another (its claim
     key); so a removed holder's outdated open does not stay for good. A holds a rotation only with
     the certificates written before it, and none ranked at B's epoch is written after it. B tells
     A of an entry served it that it did not take (served to a join it no longer counts): A counts
     it served out only after its next join. A class change is a leave and a join at both sides.
   Each rule of the design is a flag. *)
EXTENDS Integers, Sequences, FiniteSets, TLC

CONSTANTS
    MaxLog,         \* entries the world writes in S
    MaxToggleA,     \* changes of A's naming
    MaxToggleB,     \* changes of B's naming
    MaxDrop,        \* connection drops
    MaxJoin,        \* joins (a bound well past what the design needs: a storm violates JoinsBounded)
    Regrant,        \* B may be granted again (an entry boxing B at the new epoch)
    CapRule,        \* A serves an outdated B less than everything
    EntryRule,      \* ... by entry: only what ends B's epoch (FALSE: by position, up to its end)
    ClaimServe,     \* ... and what boxes B, once B proved its claim key at A's head
    OutdatedJoin,      \* B joins a member it is outdated from where it stands
    WidenRejoin,    \* B joins again from where it stands when told outdated again
    CapFirst,       \* A tells an end (or its change) before any later stream message
    CapHold,        \* B's position stands where it was told it is outdated (FALSE: it follows the cursor)
    CapRejoin,      \* B joins again once told whole (or a position cap rises)
    TellFirst,      \* a side acts on nothing more (B joins, A reads) until its naming is told
    Instant,        \* a side states a change of its naming in the step that makes it
    Resend,         \* a statement not acknowledged is sent again on the next connection
    WidenRestart,   \* B widening from stub to read joins from the start
    DoneClose,      \* A closes an outdated open of a removed B, keeping its credential, which opens nothing more
    DoneWaits       \* ... only once B was served everything A serves it (FALSE: as soon as B is removed)

NONE == -1  \* no cap: whole (a cap may stand at position 0)
HERE == MaxLog + 1  \* told outdated: B stands where it is
WIDE == MaxLog + 2  \* told outdated, served what boxes B too
\* content, other role entry, a rotation removing B, a certificate ranked at B's epoch, an entry
\* boxing B at the new epoch (a grant after the removal, or a re-seal)
Kinds == {"w", "r", "rot", "cert", "box"}

VARIABLES
    hist,               \* the world's entries of S, in write order
    log, cred,          \* A's log: indices of hist, in A's receipt order; B's credential at A
    nA, nB,             \* each side's own naming
    tA, tB,             \* what each side last told ("?": to be told again)
    ackA, ackB,         \* the peer acknowledged it
    rA, rB,             \* each side's replica of the peer's statement
    a2b, b2a, conn,
    joinedA, jA, sp,    \* A serves join jA from position sp
    toldCap,
    joinedB, jB, pos, capB, got,
    sA, sB,             \* each side's statements sent: the position an acknowledgement names
    done,               \* A closed B's outdated open served out, keeping its credential (DoneClose)
    lost,               \* B dropped S since A closed it so: A owes it nothing more
    shortA,             \* B told A it does not hold an entry A served it, since B's last join
    leak, refused, cnt
vars == <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a, conn,
          joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, done, lost, shortA, leak, refused, cnt>>

Min(a, b) == IF a < b THEN a ELSE b
Max(S) == CHOOSE x \in S : \A y \in S : y <= x
Kind(p) == hist[log[p]]
Supersedes(p) == Kind(p) \in {"rot", "cert"}
HasRot == \E p \in 1..Len(log) : Kind(p) = "rot"
Outdated == HasRot /\ cred # "head"
\* What A tells B, from what A holds now: whole (NONE), outdated (HERE), or today's position cap.
Cap == IF ~Outdated THEN NONE
       ELSE IF EntryRule THEN (IF ClaimServe /\ cred = "claim" THEN WIDE ELSE HERE)
       ELSE Max({p \in 1..Len(log) : Supersedes(p)})
Boxes(p) == Kind(p) = "box" /\ cred = "claim"
\* What A serves an outdated B by its rule.
Entitled(p) == ~Outdated \/ IF EntryRule THEN Supersedes(p) \/ (ClaimServe /\ Boxes(p)) ELSE p <= Cap
\* What B is owed, from what A holds: the superseding entries of its epoch, and what boxes it once it proved
\* the claim key those boxes carry.
Owed(p) == ~Outdated \/ Supersedes(p) \/ Boxes(p)
\* The oracle, from the world's history: an entry written after the rotation that is no end of
\* B's epoch (content or role entries under the new epoch).
Forbidden(i) == hist[i] \in {"w", "r"} /\ \E j \in 1..(i - 1) : hist[j] = "rot"
SharedA == nA = "read" /\ rA # "no"
SharedB == nB # "no" /\ rB = "read"
\* What A serves B of event p: a stub class gets role entries alone.
Carry(p) == (Entitled(p) \/ ~CapRule) /\ (rA = "read" \/ Kind(p) # "w")

Init ==
    /\ hist = <<>> /\ log = <<>> /\ cred = "old"
    /\ nA = "read" /\ nB = "read"
    /\ tA = "no" /\ tB = "no" /\ ackA = TRUE /\ ackB = TRUE
    /\ rA = "no" /\ rB = "no"
    /\ a2b = <<>> /\ b2a = <<>> /\ conn = TRUE
    /\ joinedA = FALSE /\ jA = 0 /\ sp = 0 /\ toldCap = NONE
    /\ joinedB = FALSE /\ jB = 0 /\ pos = 0 /\ capB = NONE /\ got = {}
    /\ sA = 0 /\ sB = 0 /\ leak = FALSE /\ refused = FALSE /\ done = FALSE /\ lost = FALSE /\ shortA = FALSE
    /\ cnt = [ta |-> 0, tb |-> 0, drop |-> 0]

\* A change of a side's naming is stated in the step that makes it, while connected (Instant);
\* else, or without Instant, it waits for Tell.
SayA(v) ==
    IF conn /\ Instant
    THEN a2b' = Append(a2b, [t |-> "stmt", v |-> v, s |-> sA + 1]) /\ tA' = v /\ ackA' = FALSE /\ sA' = sA + 1
    ELSE UNCHANGED <<hist, a2b, tA, ackA, sA>>
SayB(v) ==
    IF conn /\ Instant
    THEN b2a' = Append(b2a, [t |-> "stmt", v |-> v, s |-> sB + 1]) /\ tB' = v /\ ackB' = FALSE /\ sB' = sB + 1
    ELSE UNCHANGED <<hist, b2a, tB, ackB, sB>>

\* ---- the world ----
Write(k) ==
    /\ Len(hist) < MaxLog
    /\ k = "rot" => \A i \in 1..Len(hist) : hist[i] # "rot"
    /\ k = "box" => Regrant /\ \E i \in 1..Len(hist) : hist[i] = "rot"
    /\ k = "cert" /\ DoneClose => \A i \in 1..Len(hist) : hist[i] # "rot"
    /\ hist' = Append(hist, k)
    /\ UNCHANGED <<log, sA, sB, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt, done, lost, shortA>>

\* A logs an entry it lacks, whatever its place in write order.
Log(i) ==
    /\ \A p \in 1..Len(log) : log[p] # i
    /\ hist[i] = "rot" /\ DoneClose => \A j \in 1..Len(hist) : hist[j] = "cert" => \E p \in 1..Len(log) : log[p] = j
    /\ log' = Append(log, i)
    /\ UNCHANGED <<hist, sA, sB, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt, done, lost, shortA>>

\* A credential other than the one A closed the open by opens it again.
Reopen ==
    IF done THEN done' = FALSE /\ lost' = FALSE /\ nA' = "read" /\ SayA("read") /\ UNCHANGED shortA
    ELSE UNCHANGED <<done, nA, a2b, tA, ackA, sA, lost, shortA>>

\* B proves its claim key at A's head: A logged an entry boxing it (a Hit by the claim key).
ProveClaim ==
    /\ conn /\ HasRot /\ cred = "old"
    /\ \E p \in 1..Len(log) : Kind(p) = "box"
    /\ cred' = "claim"
    /\ Reopen
    /\ UNCHANGED <<hist, sB, log, nB, tB, ackB, rA, rB, b2a, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

\* B took its new epoch from a box it holds and proves a credential of the head: whole again.
DoRegrant ==
    /\ HasRot /\ cred # "head"
    /\ \E i \in got : hist[i] = "box"
    /\ cred' = "head"
    /\ Reopen
    /\ UNCHANGED <<hist, sB, log, nB, tB, ackB, rA, rB, b2a, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

ToggleA ==
    /\ cnt.ta < MaxToggleA
    /\ nA' = IF nA = "read" THEN "no" ELSE "read"
    /\ cnt' = [cnt EXCEPT !.ta = @ + 1]
    /\ joinedA' = (joinedA /\ nA' = "read")
    /\ SayA(nA')
    \* A stopping and following S again keeps no spent credential
    /\ done' = FALSE
    /\ UNCHANGED <<hist, sB, log, cred, nB, tB, ackB, rA, rB, b2a, conn,
                   jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, lost, shortA>>

\* B's naming moves; dropping S forgets it, widening from stub to read starts again.
ToggleB(v) ==
    /\ cnt.tb < MaxToggleB /\ v # nB
    /\ nB' = v
    /\ cnt' = [cnt EXCEPT !.tb = @ + 1]
    /\ LET forget == v = "no"
           widen == nB = "stub" /\ v = "read" /\ WidenRestart
       IN /\ pos' = IF forget \/ widen THEN 0 ELSE pos
          /\ got' = IF forget THEN {} ELSE got
          /\ lost' = (lost \/ (forget /\ done))
          \* a class change is a leave and a join: B joins again (from where it stands, or the
          \* start; modelled with DoneClose alone, which reads it)
          /\ joinedB' = (joinedB /\ v # "no" /\ ~widen /\ ~DoneClose)
    /\ SayB(v)
    /\ UNCHANGED <<hist, sA, log, cred, nA, tA, ackA, rA, rB, a2b, conn,
                   joinedA, jA, sp, toldCap, jB, capB, leak, refused, done, shortA>>

Drop ==
    /\ conn /\ cnt.drop < MaxDrop
    /\ conn' = FALSE
    /\ cnt' = [cnt EXCEPT !.drop = @ + 1]
    /\ a2b' = <<>> /\ b2a' = <<>>
    /\ joinedA' = FALSE /\ joinedB' = FALSE
    /\ toldCap' = NONE /\ capB' = NONE
    /\ tA' = IF ackA \/ ~Resend THEN tA ELSE "?"
    /\ tB' = IF ackB \/ ~Resend THEN tB ELSE "?"
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, ackA, ackB, rA, rB, jA, sp, jB, pos, got, leak, refused, done, lost, shortA>>

Connect ==
    /\ ~conn /\ conn' = TRUE
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt, done, lost, shortA>>

\* ---- A ----
TellA ==
    /\ conn /\ tA # nA
    /\ a2b' = Append(a2b, [t |-> "stmt", v |-> nA, s |-> sA + 1])
    /\ tA' = nA /\ ackA' = FALSE /\ sA' = sA + 1
    /\ UNCHANGED <<hist, sB, log, cred, nA, nB, tB, ackB, rA, rB, b2a, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt, done, lost, shortA>>

TellCap ==
    /\ conn /\ toldCap # Cap
    /\ a2b' = Append(a2b, [t |-> "cap", v |-> Cap])
    /\ toldCap' = Cap
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, b2a, conn,
                   joinedA, jA, sp, joinedB, jB, pos, capB, got, leak, refused, cnt, done, lost, shortA>>

Serve ==
    /\ conn /\ joinedA /\ SharedA /\ sp < Len(log)
    /\ toldCap = Cap \/ ~CapFirst
    /\ LET p == sp + 1 IN
       /\ a2b' = Append(a2b, [t |-> "ev", j |-> jA, p |-> p, c |-> Carry(p)])
       /\ sp' = p
       /\ leak' = (leak \/ (Carry(p) /\ Outdated /\ Forbidden(log[p])))
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, b2a, conn,
                   joinedA, jA, toldCap, joinedB, jB, pos, capB, got, refused, cnt, done, lost, shortA>>

RecvA ==
    /\ conn /\ b2a # <<>>
    /\ tA = nA \/ ~TellFirst
    /\ LET m == Head(b2a) IN
       /\ b2a' = Tail(b2a)
       /\ CASE m.t = "stmt" ->
               /\ rA' = m.v
               /\ a2b' = Append(a2b, [t |-> "ack", s |-> m.s])
               \* a class change is a leave and a join: A waits for B's join again (modelled with
               \* DoneClose alone, which reads it)
               /\ joinedA' = (joinedA /\ nA = "read" /\ m.v # "no" /\ (m.v = rA \/ ~DoneClose))
               /\ UNCHANGED <<hist, ackA, jA, sp, refused, done, lost, shortA>>
            [] m.t = "ack" ->
               /\ ackA' = (ackA \/ m.s = sA)
               /\ UNCHANGED <<hist, rA, a2b, joinedA, jA, sp, refused, done, lost, shortA>>
            [] m.t = "join" ->
               IF SharedA
               THEN /\ joinedA' = TRUE /\ jA' = m.j /\ sp' = m.p /\ shortA' = FALSE
                    /\ UNCHANGED <<hist, rA, ackA, a2b, refused, done, lost>>
               ELSE /\ a2b' = Append(a2b, [t |-> "refused", j |-> m.j])
                    /\ UNCHANGED <<hist, rA, ackA, joinedA, jA, sp, refused, done, lost, shortA>>
            [] m.t = "short" ->
               \* of what A served B's latest join (an earlier join's is covered by that one)
               /\ shortA' = (shortA \/ m.j = jA)
               /\ UNCHANGED <<hist, rA, ackA, a2b, joinedA, jA, sp, refused, done, lost>>
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackB, rB, conn, toldCap,
                   joinedB, jB, pos, capB, got, leak, cnt, done, lost>>

\* ---- B ----
TellB ==
    /\ conn /\ tB # nB
    /\ b2a' = Append(b2a, [t |-> "stmt", v |-> nB, s |-> sB + 1])
    /\ tB' = nB /\ ackB' = FALSE /\ sB' = sB + 1
    /\ UNCHANGED <<hist, sA, log, cred, nA, nB, tA, ackA, rA, rB, a2b, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt, done, lost, shortA>>

Join ==
    /\ conn /\ SharedB /\ ~joinedB
    /\ capB = NONE \/ OutdatedJoin
    /\ tB = nB \/ ~TellFirst
    /\ jB' = jB + 1 /\ joinedB' = TRUE
    /\ b2a' = Append(b2a, [t |-> "join", j |-> jB + 1, p |-> pos])
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, conn,
                   joinedA, jA, sp, toldCap, pos, capB, got, leak, refused, cnt, done, lost, shortA>>

RecvB ==
    /\ conn /\ a2b # <<>>
    /\ LET m == Head(a2b) IN
       /\ a2b' = Tail(a2b)
       /\ CASE m.t = "stmt" ->
               /\ rB' = m.v
               /\ b2a' = Append(b2a, [t |-> "ack", s |-> m.s])
               /\ joinedB' = (joinedB /\ m.v = "read")
               /\ UNCHANGED <<hist, ackB, pos, capB, got, done, lost, shortA>>
            [] m.t = "ack" ->
               /\ ackB' = (ackB \/ m.s = sB)
               /\ UNCHANGED <<hist, rB, b2a, joinedB, pos, capB, got, done, lost, shortA>>
            [] m.t = "cap" ->
               LET stand == m.v \in {HERE, WIDE}
                   rise == capB # NONE /\ (m.v = NONE \/ (~stand /\ m.v > capB))
                   \* told outdated again while standing: joined again from where it stands
                   again == capB # NONE /\ stand /\ WidenRejoin
               IN
               /\ capB' = IF stand THEN (IF capB # NONE THEN capB ELSE pos) ELSE m.v
               /\ pos' = IF m.v # NONE /\ ~stand /\ CapHold THEN Min(pos, m.v) ELSE pos
               /\ joinedB' = (joinedB /\ ~(rise /\ CapRejoin) /\ ~again /\ (OutdatedJoin \/ ~stand))
               /\ UNCHANGED <<hist, rB, ackB, b2a, got, done, lost, shortA>>
            [] m.t = "ev" ->
               IF joinedB /\ m.j = jB
               THEN /\ got' = IF m.c THEN got \cup {log[m.p]} ELSE got
                    /\ pos' = IF capB = NONE \/ ~CapHold THEN m.p ELSE Min(m.p, capB)
                    /\ UNCHANGED <<hist, rB, ackB, b2a, joinedB, capB, done, lost, shortA>>
               \* an entry served it is not held: B tells A so (spec/sync-streams.md §4 Reports)
               ELSE /\ b2a' = IF m.c /\ DoneClose THEN Append(b2a, [t |-> "short", j |-> m.j]) ELSE b2a
                    /\ UNCHANGED <<hist, rB, ackB, joinedB, pos, capB, got, done, lost, shortA>>
            [] m.t = "refused" ->
               UNCHANGED <<hist, rB, ackB, b2a, joinedB, pos, capB, got, done, lost, shortA>>
    /\ refused' = (refused \/ (Head(a2b).t = "refused" /\ Head(a2b).j = jB /\ joinedB /\ SharedB))
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackA, rA, conn,
                   joinedA, jA, sp, toldCap, jB, leak, cnt, done, lost, shortA>>

\* B holds no role here: no box regranting it is logged at A.
Removed == HasRot /\ ~\E p \in 1..Len(log) : Kind(p) = "box"
\* B was served everything A serves it, by what A knows: B's join read to A's log end, the end
\* told, every message between them applied, and B told A of no entry served it that it does not
\* hold since that join.
ServedOut == SharedA /\ joinedA /\ ~shortA /\ sp = Len(log) /\ toldCap = Cap /\ a2b = <<>> /\ b2a = <<>>
DoneA ==
    /\ DoneClose /\ conn /\ ~done /\ nA = "read"
    /\ Outdated /\ cred = "old" /\ Removed
    /\ ServedOut \/ ~DoneWaits
    /\ done' = TRUE /\ nA' = "no" /\ joinedA' = FALSE /\ lost' = FALSE
    /\ SayA("no")
    /\ UNCHANGED <<hist, sB, log, cred, nB, tB, ackB, rA, rB, b2a, conn,
                   jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt, shortA>>

Honest == TellA \/ TellCap \/ Serve \/ RecvA \/ TellB \/ Join \/ RecvB \/ DoneA
World ==
    \/ \E k \in Kinds : Write(k)
    \/ \E i \in 1..Len(hist) : Log(i)
    \/ ProveClaim \/ DoRegrant \/ ToggleA \/ \E v \in {"no", "stub", "read"} : ToggleB(v)
    \/ Drop \/ Connect
Next == Honest \/ World
Spec == Init /\ [][Next]_vars

Bound == jB <= MaxJoin

\* A node holding B's removal serves B nothing written after it but what ends B's epoch, whatever
\* order it logged entries in (the oracle is the world's write order, not A's log).
Safe == ~leak
\* A refusal reaches B only once B no longer counts that join: it carries nothing B acts on.
NoRefusal == ~refused
\* No storm: joins stay within a bound the design never reaches.
JoinsBounded == jB < MaxJoin
\* Quiet: connected, and nothing either side may do.
Quiet == conn /\ ~ENABLED Honest
\* Quiet, both sides compute one shared set.
Agree == Quiet => (SharedA = SharedB)
\* Quiet and shared, B holds every event A holds it owed (the position rule: entitled to by
\* that rule), of its class.
Due(p) == IF EntryRule THEN Owed(p) ELSE Entitled(p)
Complete == (Quiet /\ SharedB) =>
    \A p \in 1..Len(log) : (Due(p) /\ (nB = "read" \/ Kind(p) # "w")) => log[p] \in got
\* Closed served out, B holds everything it is owed (unless it dropped S since: a removed
\* holder following S again is owed nothing more by a node that served it out).
Served == (Quiet /\ done /\ ~lost) => \A p \in 1..Len(log) : (Owed(p) /\ (nB = "read" \/ Kind(p) # "w")) => log[p] \in got
\* Quiet, a removed B shares nothing outdated: its open does not stay for good.
Goes == (Quiet /\ Outdated /\ cred = "old" /\ Removed) => ~SharedB
====
