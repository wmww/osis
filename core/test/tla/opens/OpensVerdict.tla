---------------------------- MODULE OpensVerdict ----------------------------
(* notes/opens-verdict-design.md: an open as a verdict over the credentials the
   pair proved to each other and what each side holds now. One sharing point P
   and one role; a source S that holds every epoch and writes P's roles; a
   holder B that is removed, kept through rotations and granted again, and
   drops its secrets once it knows the head is past them.
   Abstract: the stream is two atomic steps (ServeWhole, ServeOutd, the report
   with them); S's filter is read as it stands; only B tests (a Hit is a set
   insert at both ends, so crossed Hits of one credential commute).
   Checked: S serves whole only a granted B (Safe); at rest a granted B reads
   the head, a removed B holding an epoch knows the head, and each side holds
   the other's open as it is (Good); the protocol always comes to rest (Live). *)
EXTENDS Naturals, Sequences

CONSTANTS MaxE, MaxRegrant, MaxReset, Cap,
          HM,         \* where S owes a head move told: "notWhole" (P not served whole: the design) | "notOpen" (no open held)
          Retell,     \* a HeadMoved lost with its connection is owed again
          Restate,    \* a statement lost with its connection is stated again
          PeerCloses  \* the event rule: a peer's close closes this side's open and re-marks P

VARIABLES E, granted, boxed, rboxed, cv, shownC, \* S: head epoch; B granted; epochs boxed to B, by a rotation; claim version; epochs its filter shows B's claim at
          heldB, headB,                       \* B: epochs held, head known
          provS, provB,                       \* credentials proven, as each side holds them
          triedB, outB,                       \* B's Hits answered; its Hit in flight
          statedS, statedB, peerS, peerB,     \* open statements: last sent; the peer's as held
          told, served,                       \* S: the head it told B; the head B reported served out at
          heard, asked,                       \* B: the epoch a Head answer gave (connection-lived); asked since its last change
          toS, toB, regrants, resets

envS == <<E, granted, boxed, rboxed, cv, shownC>>
vars == <<envS, heldB, headB, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, asked, toS, toB, regrants, resets>>

None == <<>>
P(e) == <<"P", e>>
C(e) == <<"C", e>>
Stmt(v) == IF v = "closed" THEN "closed" ELSE "open"

\* ---- the verdicts: functions of what is held now and what was proven ----
VS == IF \E x \in provS : x[2] = E THEN "whole"
      ELSE IF provS = {} THEN "closed"
      ELSE IF ~granted /\ served = E THEN "closed"   \* served out
      ELSE "outd"
AdmB(x) == x[1] = "C" \/ x[2] \in heldB
VB == IF \E x \in provB : AdmB(x) /\ x[2] = headB THEN "whole"
      ELSE IF \E x \in provB : AdmB(x) THEN "outd"
      ELSE "closed"
Shared == VS # "closed" /\ peerS = "open" /\ VB # "closed" /\ peerB = "open"
AnswersHead == granted \/ VS # "closed"
Best == LET es == {x[2] : x \in provS} IN CHOOSE e \in es : \A f \in es : f <= e
Tests == {P(e) : e \in heldB} \cup (IF heard # 0 /\ heard \in shownC THEN {C(heard)} ELSE {})
Untested == Tests \ (provB \cup triedB)

Init == /\ E = 1 /\ granted = TRUE /\ boxed = {1} /\ rboxed = {} /\ cv = 0 /\ shownC = {1}
        /\ heldB = {1} /\ headB = 1
        /\ provS = {} /\ provB = {} /\ triedB = {} /\ outB = None
        /\ statedS = "closed" /\ statedB = "closed" /\ peerS = "closed" /\ peerB = "closed"
        /\ told = <<1, 0>> /\ served = 0 /\ heard = 0 /\ asked = FALSE
        /\ toS = <<>> /\ toB = <<>> /\ regrants = 0 /\ resets = 0

\* ---- what S's users do ----
Remove == /\ granted /\ E < MaxE
          /\ granted' = FALSE /\ E' = E + 1
          /\ UNCHANGED <<boxed, rboxed, cv, shownC, heldB, headB, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, asked, toS, toB, regrants, resets>>
Rotate == /\ E < MaxE
          /\ E' = E + 1
          /\ boxed' = IF granted THEN boxed \cup {E + 1} ELSE boxed
          /\ rboxed' = IF granted THEN rboxed \cup {E + 1} ELSE rboxed
          /\ shownC' = IF granted THEN shownC \cup {E + 1} ELSE shownC
          /\ UNCHANGED <<granted, cv, heldB, headB, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, asked, toS, toB, regrants, resets>>
Regrant == /\ ~granted /\ regrants < MaxRegrant
           /\ granted' = TRUE /\ boxed' = boxed \cup {E} /\ cv' = cv + 1 /\ shownC' = shownC \cup {E}
           /\ triedB' = triedB \ {C(E)}      \* S's filter addition: a new entry is tested anew
           /\ regrants' = regrants + 1
           /\ UNCHANGED <<E, rboxed, heldB, headB, provS, provB, outB, statedS, statedB, peerS, peerB, told, served, heard, asked, toS, toB, resets>>
In(ch, t) == \E i \in 1..Len(ch) : ch[i].t = t
Reset == /\ resets < MaxReset
         /\ resets' = resets + 1
         /\ toS' = <<>> /\ toB' = <<>> /\ outB' = None /\ heard' = 0
         \* a Hit or Head unanswered, or a test due, is tested again at the take; else nothing is
         /\ asked' = IF outB # None \/ Untested # {} \/ In(toS, "head") \/ In(toB, "headans") THEN FALSE ELSE asked
         /\ statedS' = IF Restate /\ In(toB, "open") THEN "unsent" ELSE statedS
         /\ statedB' = IF Restate /\ In(toS, "open") THEN "unsent" ELSE statedB
         /\ told' = IF Retell /\ In(toB, "moved") THEN None ELSE told
         /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, peerS, peerB, served, regrants>>
Env == Remove \/ Rotate \/ Regrant \/ Reset

\* ---- the stream, abstract ----
ServeWhole == /\ Shared /\ VS = "whole" /\ (headB # E \/ ~(boxed \subseteq heldB))
              /\ headB' = E /\ heldB' = heldB \cup boxed
              /\ asked' = FALSE
              /\ UNCHANGED <<envS, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, toS, toB, regrants, resets>>
\* the superseding entries of the newest proven epoch: the rotations past it, with the boxes they carry
ServeOutd == /\ Shared /\ VS = "outd"
             /\ LET got == {e \in rboxed : e > Best} IN
                /\ (headB # E \/ served # E \/ ~(got \subseteq heldB))
                /\ headB' = E /\ served' = E /\ heldB' = heldB \cup got
                /\ asked' = IF headB # E \/ ~(got \subseteq heldB) THEN FALSE ELSE asked
             /\ UNCHANGED <<envS, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, heard, toS, toB, regrants, resets>>
\* lost access: B, knowing the head is past what it holds, drops its secrets
Drop == /\ heldB # {} /\ headB \notin heldB
        /\ heldB' = {} /\ provB' = {x \in provB : x[1] = "C"} /\ triedB' = {x \in triedB : x[1] = "C"}
        /\ asked' = FALSE
        /\ UNCHANGED <<envS, headB, provS, outB, statedS, statedB, peerS, peerB, told, served, heard, toS, toB, regrants, resets>>

\* ---- statements: each side states its verdict as it moves ----
StateS == /\ statedS # Stmt(VS) /\ Len(toB) < Cap
          /\ toB' = Append(toB, [t |-> "open", v |-> Stmt(VS)]) /\ statedS' = Stmt(VS)
          /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, outB, statedB, peerS, peerB, told, served, heard, asked, toS, regrants, resets>>
StateB == /\ statedB # Stmt(VB) /\ Len(toS) < Cap
          /\ toS' = Append(toS, [t |-> "open", v |-> Stmt(VB)]) /\ statedB' = Stmt(VB)
          /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, outB, statedS, peerS, peerB, told, served, heard, asked, toB, regrants, resets>>

\* ---- tests: every credential held and not proven, whatever is open ----
HitB == /\ outB = None /\ Len(toS) < Cap
        /\ \E c \in Untested : toS' = Append(toS, [t |-> "hit", c |-> c]) /\ outB' = c
        /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, statedS, statedB, peerS, peerB, told, served, heard, asked, toB, regrants, resets>>

\* ---- heads ----
TellHead == /\ told # <<E, cv>> /\ AnswersHead /\ Len(toB) < Cap
            /\ IF HM = "notWhole" THEN VS # "whole" \/ peerS # "open" ELSE VS = "closed"
            /\ toB' = Append(toB, [t |-> "moved"]) /\ told' = <<E, cv>>
            /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, served, heard, asked, toS, regrants, resets>>
AskHead == /\ ~asked /\ VB # "whole" /\ outB = None /\ Untested = {} /\ Len(toS) < Cap
           /\ toS' = Append(toS, [t |-> "head"]) /\ asked' = TRUE
           /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, toB, regrants, resets>>

\* ---- receives ----
RecvS == /\ toS # <<>> /\ toS' = Tail(toS)
         /\ LET m == Head(toS) IN
            CASE m.t = "open" ->
                   /\ peerS' = m.v
                   /\ provS' = IF PeerCloses /\ m.v = "closed" THEN {} ELSE provS
                   /\ UNCHANGED toB
              [] m.t = "hit" ->
                   LET ok == IF m.c[1] = "P" THEN m.c[2] <= E ELSE granted /\ m.c[2] = E IN
                   /\ provS' = IF ok THEN provS \cup {m.c} ELSE provS
                   /\ toB' = Append(toB, [t |-> "ans", c |-> m.c, ok |-> ok])
                   /\ UNCHANGED peerS
              [] m.t = "head" ->
                   /\ toB' = Append(toB, [t |-> "headans", h |-> IF AnswersHead THEN E ELSE 0])
                   /\ UNCHANGED <<peerS, provS>>
         /\ UNCHANGED <<envS, heldB, headB, provB, triedB, outB, statedS, statedB, peerB, told, served, heard, asked, regrants, resets>>
RecvB == /\ toB # <<>> /\ toB' = Tail(toB)
         /\ LET m == Head(toB) IN
            CASE m.t = "open" ->
                   /\ peerB' = m.v
                   /\ IF PeerCloses /\ m.v = "closed" THEN provB' = {} /\ triedB' = {} ELSE UNCHANGED <<provB, triedB>>
                   /\ UNCHANGED <<outB, heard, asked>>
              [] m.t = "ans" ->
                   /\ outB' = None /\ triedB' = triedB \cup {m.c}
                   /\ provB' = IF m.ok /\ AdmB(m.c) THEN provB \cup {m.c} ELSE provB
                   /\ UNCHANGED <<peerB, heard, asked>>
              [] m.t = "moved" ->
                   /\ asked' = FALSE
                   /\ UNCHANGED <<peerB, provB, triedB, outB, heard>>
              [] m.t = "headans" ->
                   /\ heard' = IF m.h = 0 THEN heard ELSE m.h
                   /\ UNCHANGED <<peerB, provB, triedB, outB, asked>>
         /\ UNCHANGED <<envS, heldB, headB, provS, statedS, statedB, peerS, told, served, toS, regrants, resets>>

Proto == ServeWhole \/ ServeOutd \/ Drop \/ StateS \/ StateB \/ HitB \/ TellHead \/ AskHead \/ RecvS \/ RecvB
Next == Env \/ Proto
Spec == Init /\ [][Next]_vars /\ WF_vars(Proto)

Quiet == ~ENABLED Proto
Safe == (VS = "whole" => granted) /\ heldB \subseteq boxed
Good == Quiet => /\ granted => (E \in heldB /\ headB = E /\ VS = "whole" /\ VB = "whole" /\ Shared)
                 /\ (~granted /\ heldB # {}) => headB = E
                 /\ peerS = Stmt(VB) /\ peerB = Stmt(VS)
Live == []<>Quiet
=============================================================================
