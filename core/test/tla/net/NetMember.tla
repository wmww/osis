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
   - A's cap of S toward B is computed from what A holds now: none while B's credential is of the
     head, else its epoch's end (the highest position of a rotation or certificate entry ranked at
     it); a regrant lifts it. A serves S only below the cap and tells each cap change before any
     later stream message. B's position for S never passes a cap it was told; at a cap that rises
     or lifts it joins again from that position.
   - A stream message carries a cursor: A's stream moves on past events it does not serve (the
     cursor of other members), so a requester following the cursor would skip them.
   - B widening from stub to read joins from the start; B dropping S forgets what it held.
   Each rule of the design is a flag. *)
EXTENDS Naturals, Sequences, FiniteSets, TLC

CONSTANTS
    MaxLog,         \* events A logs in S
    MaxToggle,      \* changes of each side's naming
    MaxDrop,        \* connection drops
    MaxJoin,        \* joins (a bound well past what the design needs: a storm violates JoinsBounded)
    Regrant,        \* B's credential may come back (a later grant): the cap lifts
    CapRule,        \* A serves S only up to its cap
    CapFirst,       \* A tells a cap change before any later stream message
    CapHold,        \* B's position never passes a told cap (FALSE: it follows the cursor)
    CapRejoin,      \* B joins again at a cap that rises or lifts
    TellFirst,      \* a side acts on nothing more (B joins, A reads) until its naming is told
    Instant,        \* a side states a change of its naming in the step that makes it
    Resend,         \* a statement not acknowledged is sent again on the next connection
    WidenRestart    \* B widening from stub to read joins from the start

NONE == 0
Kinds == {"w", "r", "rot", "cert"}  \* content, other role entry, a rotation removing B, a certificate ranked at B's epoch

VARIABLES
    log, regranted,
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
vars == <<sA, sB, log, regranted, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a, conn,
          joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

Min(a, b) == IF a < b THEN a ELSE b
Max(S) == CHOOSE x \in S : \A y \in S : y <= x
HasRot == \E i \in 1..Len(log) : log[i] = "rot"
\* A's cap of S toward B, from what A holds now.
Cap == IF ~HasRot \/ regranted THEN NONE ELSE Max({i \in 1..Len(log) : log[i] \in {"rot", "cert"}})
Entitled(p) == Cap = NONE \/ p <= Cap
SharedA == nA = "read" /\ rA # "no"
SharedB == nB # "no" /\ rB = "read"
\* What A serves B of event p: a stub class gets role entries alone.
Carry(p) == (Entitled(p) \/ ~CapRule) /\ (rA = "read" \/ log[p] # "w")

Init ==
    /\ log = <<>> /\ regranted = FALSE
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
    ELSE UNCHANGED <<a2b, tA, ackA, sA>>
SayB(v) ==
    IF conn /\ Instant
    THEN b2a' = Append(b2a, [t |-> "stmt", v |-> v, s |-> sB + 1]) /\ tB' = v /\ ackB' = FALSE /\ sB' = sB + 1
    ELSE UNCHANGED <<b2a, tB, ackB, sB>>

\* ---- the world ----
Log(k) ==
    /\ Len(log) < MaxLog
    /\ k = "rot" => ~HasRot
    /\ k = "cert" => HasRot
    /\ log' = Append(log, k)
    /\ UNCHANGED <<sA, sB, regranted, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

DoRegrant ==
    /\ Regrant /\ HasRot /\ ~regranted
    /\ regranted' = TRUE
    /\ UNCHANGED <<sA, sB, log, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

ToggleA ==
    /\ cnt.ta < MaxToggle
    /\ nA' = IF nA = "read" THEN "no" ELSE "read"
    /\ cnt' = [cnt EXCEPT !.ta = @ + 1]
    /\ joinedA' = (joinedA /\ nA' = "read")
    /\ SayA(nA')
    /\ UNCHANGED <<sB, log, regranted, nB, tB, ackB, rA, rB, b2a, conn,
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
    /\ UNCHANGED <<sA, log, regranted, nA, tA, ackA, rA, rB, a2b, conn,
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
    /\ UNCHANGED <<sA, sB, log, regranted, nA, nB, ackA, ackB, rA, rB, jA, sp, jB, pos, got, leak, refused>>

Connect ==
    /\ ~conn /\ conn' = TRUE
    /\ UNCHANGED <<sA, sB, log, regranted, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, b2a,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

\* ---- A ----
TellA ==
    /\ conn /\ tA # nA
    /\ a2b' = Append(a2b, [t |-> "stmt", v |-> nA, s |-> sA + 1])
    /\ tA' = nA /\ ackA' = FALSE /\ sA' = sA + 1
    /\ UNCHANGED <<sB, log, regranted, nA, nB, tB, ackB, rA, rB, b2a, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

TellCap ==
    /\ conn /\ toldCap # Cap
    /\ a2b' = Append(a2b, [t |-> "cap", v |-> Cap])
    /\ toldCap' = Cap
    /\ UNCHANGED <<sA, sB, log, regranted, nA, nB, tA, tB, ackA, ackB, rA, rB, b2a, conn,
                   joinedA, jA, sp, joinedB, jB, pos, capB, got, leak, refused, cnt>>

Serve ==
    /\ conn /\ joinedA /\ SharedA /\ sp < Len(log)
    /\ toldCap = Cap \/ ~CapFirst
    /\ LET p == sp + 1 IN
       /\ a2b' = Append(a2b, [t |-> "ev", j |-> jA, p |-> p, c |-> Carry(p)])
       /\ sp' = p
       /\ leak' = (leak \/ (Carry(p) /\ ~Entitled(p)))
    /\ UNCHANGED <<sA, sB, log, regranted, nA, nB, tA, tB, ackA, ackB, rA, rB, b2a, conn,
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
               /\ UNCHANGED <<ackA, jA, sp, refused>>
            [] m.t = "ack" ->
               /\ ackA' = (ackA \/ m.s = sA)
               /\ UNCHANGED <<rA, a2b, joinedA, jA, sp, refused>>
            [] m.t = "join" ->
               IF SharedA
               THEN /\ joinedA' = TRUE /\ jA' = m.j /\ sp' = m.p
                    /\ UNCHANGED <<rA, ackA, a2b, refused>>
               ELSE /\ a2b' = Append(a2b, [t |-> "refused", j |-> m.j])
                    /\ UNCHANGED <<rA, ackA, joinedA, jA, sp, refused>>
    /\ UNCHANGED <<sA, sB, log, regranted, nA, nB, tA, tB, ackB, rB, conn, toldCap,
                   joinedB, jB, pos, capB, got, leak, cnt>>

\* ---- B ----
TellB ==
    /\ conn /\ tB # nB
    /\ b2a' = Append(b2a, [t |-> "stmt", v |-> nB, s |-> sB + 1])
    /\ tB' = nB /\ ackB' = FALSE /\ sB' = sB + 1
    /\ UNCHANGED <<sA, log, regranted, nA, nB, tA, ackA, rA, rB, a2b, conn,
                   joinedA, jA, sp, toldCap, joinedB, jB, pos, capB, got, leak, refused, cnt>>

Join ==
    /\ conn /\ SharedB /\ ~joinedB
    /\ tB = nB \/ ~TellFirst
    /\ jB' = jB + 1 /\ joinedB' = TRUE
    /\ b2a' = Append(b2a, [t |-> "join", j |-> jB + 1, p |-> pos])
    /\ UNCHANGED <<sA, sB, log, regranted, nA, nB, tA, tB, ackA, ackB, rA, rB, a2b, conn,
                   joinedA, jA, sp, toldCap, pos, capB, got, leak, refused, cnt>>

RecvB ==
    /\ conn /\ a2b # <<>>
    /\ LET m == Head(a2b) IN
       /\ a2b' = Tail(a2b)
       /\ CASE m.t = "stmt" ->
               /\ rB' = m.v
               /\ b2a' = Append(b2a, [t |-> "ack", s |-> m.s])
               /\ joinedB' = (joinedB /\ m.v = "read")
               /\ UNCHANGED <<ackB, pos, capB, got>>
            [] m.t = "ack" ->
               /\ ackB' = (ackB \/ m.s = sB)
               /\ UNCHANGED <<rB, b2a, joinedB, pos, capB, got>>
            [] m.t = "cap" ->
               LET rise == capB # NONE /\ (m.v = NONE \/ m.v > capB) IN
               /\ capB' = m.v
               /\ pos' = IF m.v # NONE /\ CapHold THEN Min(pos, m.v) ELSE pos
               /\ joinedB' = (joinedB /\ ~(rise /\ CapRejoin))
               /\ UNCHANGED <<rB, ackB, b2a, got>>
            [] m.t = "ev" ->
               IF joinedB /\ m.j = jB
               THEN /\ got' = IF m.c THEN got \cup {m.p} ELSE got
                    /\ pos' = IF capB = NONE \/ ~CapHold THEN m.p ELSE Min(m.p, capB)
                    /\ UNCHANGED <<rB, ackB, b2a, joinedB, capB>>
               ELSE UNCHANGED <<rB, ackB, b2a, joinedB, pos, capB, got>>
            [] m.t = "refused" ->
               UNCHANGED <<rB, ackB, b2a, joinedB, pos, capB, got>>
    /\ refused' = (refused \/ (Head(a2b).t = "refused" /\ Head(a2b).j = jB /\ joinedB /\ SharedB))
    /\ UNCHANGED <<sA, sB, log, regranted, nA, nB, tA, tB, ackA, rA, conn,
                   joinedA, jA, sp, toldCap, jB, leak, cnt>>

Honest == TellA \/ TellCap \/ Serve \/ RecvA \/ TellB \/ Join \/ RecvB
World ==
    \/ \E k \in Kinds : Log(k)
    \/ DoRegrant \/ ToggleA \/ \E v \in {"no", "stub", "read"} : ToggleB(v)
    \/ Drop \/ Connect
Next == Honest \/ World
Spec == Init /\ [][Next]_vars

Bound == jB <= MaxJoin

\* Nothing is served past what A holds B entitled to when it serves it: no service after removal.
Safe == ~leak
\* A refusal reaches B only once B no longer counts that join: it carries nothing B acts on.
NoRefusal == ~refused
\* No storm: joins stay within a bound the design never reaches.
JoinsBounded == jB < MaxJoin
\* Quiet: connected, and nothing either side may do.
Quiet == conn /\ ~ENABLED Honest
\* Quiet, both sides compute one shared set.
Agree == Quiet => (SharedA = SharedB)
\* Quiet and shared, B holds every event A holds it entitled to, of its class.
Complete == (Quiet /\ SharedB) =>
    \A p \in 1..Len(log) : (Entitled(p) /\ (nB = "read" \/ log[p] # "w")) => p \in got
====
