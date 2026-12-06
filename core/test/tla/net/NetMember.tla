---- MODULE NetMember ----
(* Membership and ending as functions (notes/opens-design.md): one unit S between server A and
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
   - B is ended at A once A holds the rotation removing it, until B holds a credential of the
     head again. Ended, A serves B only the entries ending B's epoch: the rotation and the
     certificate entries ranked at B's epoch (EntryRule; FALSE: the position rule, served
     everything up to the highest position of such an entry), and once B proved its claim key at
     A's head (a regrant boxing B, logged at A: `cred` "claim"), the entries boxing B (ClaimServe).
     B takes its new epoch from such a box, and then proves a credential of the head (`cred`
     "head"): whole again. A tells B it is ended before any later stream message, and again when
     what it serves widens (B's claim proven); B's position stands where it was told (never
     passing it) until told whole again, and then B joins again from there. Standing, B still
     joins from where it stands (EndedJoin), and joins again from there when told ended again
     (WidenRejoin); such a join moves nothing of where it stands.
   - A stream message carries a cursor: A's stream moves on past events it does not serve (the
     cursor of other members), so a requester following the cursor would skip them.
   - B widening from stub to read joins from the start; B dropping S forgets what it held.
   Each rule of the design is a flag. *)
EXTENDS Integers, Sequences, FiniteSets, TLC

CONSTANTS
    MaxLog,         \* entries the world writes in S
    MaxToggle,      \* changes of each side's naming
    MaxDrop,        \* connection drops
    MaxJoin,        \* joins (a bound well past what the design needs: a storm violates JoinsBounded)
    Regrant,        \* B may be granted again (an entry boxing B at the new epoch)
    CapRule,        \* A serves an ended B less than everything
    EntryRule,      \* ... by entry: only what ends B's epoch (FALSE: by position, up to its end)
    ClaimServe,     \* ... and what boxes B, once B proved its claim key at A's head
    EndedJoin,      \* B joins a member it stands ended from where it stands
    WidenRejoin,    \* B joins again from where it stands when told ended again
    CapFirst,       \* A tells an end (or its change) before any later stream message
    CapHold,        \* B's position stands where it was told it is ended (FALSE: it follows the cursor)
    CapRejoin,      \* B joins again once told whole (or a position cap rises)
    TellFirst,      \* a side acts on nothing more (B joins, A reads) until its naming is told
    Instant,        \* a side states a change of its naming in the step that makes it
    Resend,         \* a statement not acknowledged is sent again on the next connection
    WidenRestart    \* B widening from stub to read joins from the start

NONE == -1  \* no cap: whole (a cap may stand at position 0)
HERE == MaxLog + 1  \* told ended: B stands where it is
WIDE == MaxLog + 2  \* told ended, served what boxes B too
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
    leak, refused, cnt
vars == <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a, conn,
          joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

Min(a, b) == IF a < b THEN a ELSE b
Max(S) == CHOOSE x \in S : \A y \in S : y <= x
Kind(p) == hist[log[p]]
Ends(p) == Kind(p) \in {"rot", "cert"}
HasRot == \E p \in 1..Len(log) : Kind(p) = "rot"
Ended == HasRot /\ cred # "head"
\* What A tells B, from what A holds now: whole (NONE), ended (HERE), or today's position cap.
Cap == IF ~Ended THEN NONE
       ELSE IF EntryRule THEN (IF ClaimServe /\ cred = "claim" THEN WIDE ELSE HERE)
       ELSE Max({p \in 1..Len(log) : Ends(p)})
Boxes(p) == Kind(p) = "box" /\ cred = "claim"
\* What A serves an ended B by its rule.
Entitled(p) == ~Ended \/ IF EntryRule THEN Ends(p) \/ (ClaimServe /\ Boxes(p)) ELSE p <= Cap
\* What B is owed, from what A holds: what ends its epoch, and what boxes it once it proved
\* the claim key those boxes carry.
Owed(p) == ~Ended \/ Ends(p) \/ Boxes(p)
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
    /\ sA = 0 /\ sB = 0 /\ leak = FALSE /\ refused = FALSE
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
    /\ hist' = Append(hist, k)
    /\ UNCHANGED <<log, sA, sB, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

\* A logs an entry it lacks, whatever its place in write order.
Log(i) ==
    /\ \A p \in 1..Len(log) : log[p] # i
    /\ log' = Append(log, i)
    /\ UNCHANGED <<hist, sA, sB, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

\* B proves its claim key at A's head: A logged an entry boxing it (a Hit by the claim key).
ProveClaim ==
    /\ conn /\ HasRot /\ cred = "old"
    /\ \E p \in 1..Len(log) : Kind(p) = "box"
    /\ cred' = "claim"
    /\ UNCHANGED <<hist, sA, sB, log, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

\* B took its new epoch from a box it holds and proves a credential of the head: whole again.
DoRegrant ==
    /\ HasRot /\ cred # "head"
    /\ \E i \in got : hist[i] = "box"
    /\ cred' = "head"
    /\ UNCHANGED <<hist, sA, sB, log, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

ToggleA ==
    /\ cnt.ta < MaxToggle
    /\ nA' = IF nA = "read" THEN "no" ELSE "read"
    /\ cnt' = [cnt EXCEPT !.ta = @ + 1]
    /\ joinedA' = (joinedA /\ nA' = "read")
    /\ SayA(nA')
    /\ UNCHANGED <<hist, sB, log, cred, nB, tB, ackB, rA, rB, b2a, conn,
                   jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused>>

\* B's naming moves; dropping S forgets it, widening from stub to read starts again.
ToggleB(v) ==
    /\ cnt.tb < MaxToggle /\ v # nB
    /\ nB' = v
    /\ cnt' = [cnt EXCEPT !.tb = @ + 1]
    /\ LET forget == v = "no"
           widen == nB = "stub" /\ v = "read" /\ WidenRestart
       IN /\ pos' = IF forget \/ widen THEN 0 ELSE pos
          /\ got' = IF forget THEN {} ELSE got
          /\ joinedB' = (joinedB /\ v # "no" /\ ~widen)
    /\ SayB(v)
    /\ UNCHANGED <<hist, sA, log, cred, nA, tA, ackA, rA, rB, a2b, conn,
                   joinedA, jA, sp, toldCap, jB, capB, leak, refused>>

Drop ==
    /\ conn /\ cnt.drop < MaxDrop
    /\ conn' = FALSE
    /\ cnt' = [cnt EXCEPT !.drop = @ + 1]
    /\ a2b' = <<>> /\ b2a' = <<>>
    /\ joinedA' = FALSE /\ joinedB' = FALSE
    /\ toldCap' = NONE /\ capB' = NONE
    /\ tA' = IF ackA \/ ~Resend THEN tA ELSE "?"
    /\ tB' = IF ackB \/ ~Resend THEN tB ELSE "?"
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, ackA, ackB, rA, rB, jA, sp, jB, pos, got, leak, refused>>

Connect ==
    /\ ~conn /\ conn' = TRUE
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

\* ---- A ----
TellA ==
    /\ conn /\ tA # nA
    /\ a2b' = Append(a2b, [t |-> "stmt", v |-> nA, s |-> sA + 1])
    /\ tA' = nA /\ ackA' = FALSE /\ sA' = sA + 1
    /\ UNCHANGED <<hist, sB, log, cred, nA, nB, tB, ackB, rA, rB, b2a, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

TellCap ==
    /\ conn /\ toldCap # Cap
    /\ a2b' = Append(a2b, [t |-> "cap", v |-> Cap])
    /\ toldCap' = Cap
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, b2a, conn,
                   joinedA, jA, sp, joinedB, jB, pos, capB, got, leak, refused, cnt>>

Serve ==
    /\ conn /\ joinedA /\ SharedA /\ sp < Len(log)
    /\ toldCap = Cap \/ ~CapFirst
    /\ LET p == sp + 1 IN
       /\ a2b' = Append(a2b, [t |-> "ev", j |-> jA, p |-> p, c |-> Carry(p)])
       /\ sp' = p
       /\ leak' = (leak \/ (Carry(p) /\ Ended /\ Forbidden(log[p])))
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, b2a, conn,
                   joinedA, jA, toldCap, joinedB, jB, pos, capB, got, refused, cnt>>

RecvA ==
    /\ conn /\ b2a # <<>>
    /\ tA = nA \/ ~TellFirst
    /\ LET m == Head(b2a) IN
       /\ b2a' = Tail(b2a)
       /\ CASE m.t = "stmt" ->
               /\ rA' = m.v
               /\ a2b' = Append(a2b, [t |-> "ack", s |-> m.s])
               /\ joinedA' = (joinedA /\ nA = "read" /\ m.v # "no")
               /\ UNCHANGED <<hist, ackA, jA, sp, refused>>
            [] m.t = "ack" ->
               /\ ackA' = (ackA \/ m.s = sA)
               /\ UNCHANGED <<hist, rA, a2b, joinedA, jA, sp, refused>>
            [] m.t = "join" ->
               IF SharedA
               THEN /\ joinedA' = TRUE /\ jA' = m.j /\ sp' = m.p
                    /\ UNCHANGED <<hist, rA, ackA, a2b, refused>>
               ELSE /\ a2b' = Append(a2b, [t |-> "refused", j |-> m.j])
                    /\ UNCHANGED <<hist, rA, ackA, joinedA, jA, sp, refused>>
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackB, rB, conn, toldCap,
                   joinedB, jB, pos, capB, got, leak, cnt>>

\* ---- B ----
TellB ==
    /\ conn /\ tB # nB
    /\ b2a' = Append(b2a, [t |-> "stmt", v |-> nB, s |-> sB + 1])
    /\ tB' = nB /\ ackB' = FALSE /\ sB' = sB + 1
    /\ UNCHANGED <<hist, sA, log, cred, nA, nB, tA, ackA, rA, rB, a2b, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

Join ==
    /\ conn /\ SharedB /\ ~joinedB
    /\ capB = NONE \/ EndedJoin
    /\ tB = nB \/ ~TellFirst
    /\ jB' = jB + 1 /\ joinedB' = TRUE
    /\ b2a' = Append(b2a, [t |-> "join", j |-> jB + 1, p |-> pos])
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, conn,
                   joinedA, jA, sp, toldCap, pos, capB, got, leak, refused, cnt>>

RecvB ==
    /\ conn /\ a2b # <<>>
    /\ LET m == Head(a2b) IN
       /\ a2b' = Tail(a2b)
       /\ CASE m.t = "stmt" ->
               /\ rB' = m.v
               /\ b2a' = Append(b2a, [t |-> "ack", s |-> m.s])
               /\ joinedB' = (joinedB /\ m.v = "read")
               /\ UNCHANGED <<hist, ackB, pos, capB, got>>
            [] m.t = "ack" ->
               /\ ackB' = (ackB \/ m.s = sB)
               /\ UNCHANGED <<hist, rB, b2a, joinedB, pos, capB, got>>
            [] m.t = "cap" ->
               LET stand == m.v \in {HERE, WIDE}
                   rise == capB # NONE /\ (m.v = NONE \/ (~stand /\ m.v > capB))
                   \* told ended again while standing: joined again from where it stands
                   again == capB # NONE /\ stand /\ WidenRejoin
               IN
               /\ capB' = IF stand THEN (IF capB # NONE THEN capB ELSE pos) ELSE m.v
               /\ pos' = IF m.v # NONE /\ ~stand /\ CapHold THEN Min(pos, m.v) ELSE pos
               /\ joinedB' = (joinedB /\ ~(rise /\ CapRejoin) /\ ~again /\ (EndedJoin \/ ~stand))
               /\ UNCHANGED <<hist, rB, ackB, b2a, got>>
            [] m.t = "ev" ->
               IF joinedB /\ m.j = jB
               THEN /\ got' = IF m.c THEN got \cup {log[m.p]} ELSE got
                    /\ pos' = IF capB = NONE \/ ~CapHold THEN m.p ELSE Min(m.p, capB)
                    /\ UNCHANGED <<hist, rB, ackB, b2a, joinedB, capB>>
               ELSE UNCHANGED <<hist, rB, ackB, b2a, joinedB, pos, capB, got>>
            [] m.t = "refused" ->
               UNCHANGED <<hist, rB, ackB, b2a, joinedB, pos, capB, got>>
    /\ refused' = (refused \/ (Head(a2b).t = "refused" /\ Head(a2b).j = jB /\ joinedB /\ SharedB))
    /\ UNCHANGED <<hist, sA, sB, log, cred, nA, nB, tA, tB, ackA, rA, conn,
                   joinedA, jA, sp, toldCap, jB, leak, cnt>>

Honest == TellA \/ TellCap \/ Serve \/ RecvA \/ TellB \/ Join \/ RecvB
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
====
