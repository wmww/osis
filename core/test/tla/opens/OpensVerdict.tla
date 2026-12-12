---------------------------- MODULE OpensVerdict ----------------------------
(* notes/opens-verdict-design.md: an open as a verdict over the credentials the
   pair proved to each other and what each side holds now. One sharing point P
   and one role; a source S that holds every epoch and writes P's roles; a
   holder B that is removed, kept through rotations and granted again, and
   drops its secrets once it knows the head is past them.
   B may instead follow P without reading it (Stub), and S may stop following
   P and follow it again (Forget).
   S may hold only the epochs from SrcFrom on (a source granted later), B then
   starting behind it. The generation after a Forget may be a whole one with its
   additions after it (Whole).
   Abstract: the stream is two atomic steps (ServeWhole, ServeOutd, the report
   with them); S's filter is read as it stands, but for the generation after a
   Forget; only B tests (a Hit is a set insert at both ends, so crossed Hits of
   one credential commute); Head is answered by an open only where both state it.
   Checked: S serves whole only a granted B (Safe); at rest a granted B reads
   the head, a removed B holding an epoch knows the head, and each side holds
   the other's open as it is (Good); the protocol always comes to rest (Live). *)
EXTENDS Naturals, Sequences

CONSTANTS MaxE, MaxRegrant, MaxReset, Cap,
          HM,         \* where S owes a head move told: "notWhole" (P not served whole: the design) | "notOpen" (no open held)
          Retell,     \* a HeadMoved lost with its connection is owed again
          Restate,    \* a statement lost with its connection is stated again
          PeerCloses, \* the event rule: a peer's close closes this side's open and re-marks P
          Stub,       \* B follows P without reading it: it holds no epoch, its only credential a claim key
          MaxForget,  \* how often S stops following P and follows it again
          ReHit,      \* a proof this side holds of a credential a new entry of the peer's filter shows (the peer adds what it shows unproven): "unproven" (stands) | "shown" (goes, and the credential is Hit again)
                      \* | "kept" (Hit again and kept unless that Hit is refused, cannot go, or is unanswered when the connection ends)
          Ask,        \* where B asks Head: "notWhole" (its open is not whole, closed included) | "claims" (its open stands outdated, or it tests
                      \* a claim key: at its own head where no secret it holds derives it, at a heard one, or as a stub) | "moved" (... or its record
                      \* holds a head move S told it, kept until a Head answered after it is tested at) | "movedAnswered" (... kept until that Head
                      \* is answered) | "claimsMoved" (... kept by the connection alone, until the Head is asked)
          Whole,      \* the generation after a Forget: "none" (additions) | "holds" (it may be a whole one, its additions owed after it until acknowledged)
                      \* | "passes" (... the additions after it owed by the connection alone)
          SrcFrom     \* the oldest epoch S holds (1: every epoch); B starts holding epoch 1, granted at SrcFrom

VARIABLES E, granted, boxed, rboxed, cv, shownC, \* S: head epoch; B granted; epochs boxed to B, by a rotation; claim version; epochs its filter shows B's claim at
          heldB, headB,                       \* B: epochs held, head known
          provS, provB,                       \* credentials proven, as each side holds them
          triedB, outB,                       \* B's Hits answered; its Hit in flight
          statedS, statedB, peerS, peerB,     \* open statements: last sent; the peer's as held
          told, served,                       \* S: the head it told B; the head B reported served out at
          heard, asked,                       \* B: the epoch a Head answer gave (connection-lived); asked since its last change
          toS, toB, regrants, resets, forgets, genS, \* S: a filter generation naming P owed
          again, movedB                       \* B: proofs S showed anew, Hit again; a head move S told it: "no" | "told" | "heard" (a Head answered since)

envS == <<E, granted, boxed, rboxed, cv, shownC>>
vars == <<envS, heldB, headB, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, asked, toS, toB, regrants, resets, forgets, genS, again, movedB>>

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
AnswersHead == granted \/ (VS # "closed" /\ peerS = "open")   \* by an open only where both state it
Best == LET es == {x[2] : x \in provS} IN CHOOSE e \in es : \A f \in es : f <= e
Tests == {P(e) : e \in heldB} \cup (IF heard # 0 /\ heard \in shownC THEN {C(heard)} ELSE {})
Untested == (Tests \ (provB \cup triedB)) \cup (again \cap Tests)
ClaimTester == Stub \/ headB \notin heldB \/ (heard # 0 /\ heard \notin heldB)
MovedKept == Ask \in {"moved", "movedAnswered"}     \* the head move told is the record's
AskDue == CASE Ask = "notWhole" -> VB # "whole"
            [] Ask = "claims" -> VB = "outd" \/ ClaimTester
            [] OTHER -> VB = "outd" \/ ClaimTester \/ movedB # "no"

Init == /\ E = SrcFrom /\ granted = TRUE /\ boxed = {1, SrcFrom} /\ rboxed = {} /\ cv = 0 /\ shownC = {SrcFrom}
        /\ heldB = (IF Stub THEN {} ELSE {1}) /\ headB = 1
        /\ provS = {} /\ provB = {} /\ triedB = {} /\ outB = None
        /\ statedS = "closed" /\ statedB = "closed" /\ peerS = "closed" /\ peerB = "closed"
        /\ told = (IF SrcFrom = 1 THEN <<1, 0>> ELSE None) /\ served = 0 /\ heard = 0 /\ asked = FALSE
        /\ toS = <<>> /\ toB = <<>> /\ regrants = 0 /\ resets = 0 /\ forgets = 0 /\ genS = "acked"
        /\ again = {} /\ movedB = "no"

\* ---- what S's users do ----
Remove == /\ granted /\ E < MaxE
          /\ granted' = FALSE /\ E' = E + 1
          /\ UNCHANGED <<boxed, rboxed, cv, shownC, heldB, headB, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, asked, toS, toB, regrants, resets, forgets, genS, again, movedB>>
Rotate == /\ E < MaxE
          /\ E' = E + 1
          /\ boxed' = IF granted THEN boxed \cup {E + 1} ELSE boxed
          /\ rboxed' = IF granted THEN rboxed \cup {E + 1} ELSE rboxed
          /\ shownC' = IF granted THEN shownC \cup {E + 1} ELSE shownC
          /\ UNCHANGED <<granted, cv, heldB, headB, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, asked, toS, toB, regrants, resets, forgets, genS, again, movedB>>
Regrant == /\ ~granted /\ regrants < MaxRegrant
           /\ granted' = TRUE /\ boxed' = boxed \cup {E} /\ cv' = cv + 1 /\ shownC' = shownC \cup {E}
           /\ triedB' = triedB \ {C(E)}      \* S's filter addition: a new entry is tested anew
           /\ regrants' = regrants + 1
           /\ UNCHANGED <<E, rboxed, heldB, headB, provS, provB, outB, statedS, statedB, peerS, peerB, told, served, heard, asked, toS, toB, resets, forgets, genS, again, movedB>>
In(ch, t) == \E i \in 1..Len(ch) : ch[i].t = t
Reset == /\ resets < MaxReset
         /\ resets' = resets + 1
         /\ toS' = <<>> /\ toB' = <<>> /\ outB' = None /\ heard' = 0
         \* a Hit or Head unanswered, or a test due, is tested again at the take; else nothing is
         \* so is P where the record holds a head move told
         /\ asked' = IF outB # None \/ Untested # {} \/ again # {} \/ In(toS, "head") \/ In(toB, "headans") \/ (MovedKept /\ movedB # "no") THEN FALSE ELSE asked
         /\ statedS' = IF Restate /\ In(toB, "open") THEN "unsent" ELSE statedS
         /\ statedB' = IF Restate /\ In(toS, "open") THEN "unsent" ELSE statedB
         /\ told' = IF Retell /\ In(toB, "moved") THEN None ELSE told
         \* a proof shown anew and not proven again on the connection goes with it, P tested again;
         \* a head move told is the record's (the head heard after it went with the connection) or the connection's alone
         /\ provB' = provB \ again /\ triedB' = triedB \ again /\ again' = {}
         /\ movedB' = IF MovedKept /\ movedB # "no" THEN "told" ELSE "no"
         \* a whole generation unanswered goes again; its additions owed by the connection alone are lost
         /\ genS' = CASE genS = "wholesent" -> "whole" [] genS = "after" -> "acked" [] OTHER -> genS
         /\ UNCHANGED <<envS, heldB, headB, provS, peerS, peerB, served, regrants, forgets>>
\* S stops following P and follows it again, between two of B's looks: what B proved to it is gone
\* (spec/sync-opens.md §3 `changed_at`), its head is a first head (a HeadMoved owed), and a filter
\* generation naming P is owed (SendGen), at which B tests P again. The generation adds each
\* credential S shows unproven (it carries here what S holds proven). Under "shown" B's proof of
\* a credential a new entry shows goes, and B Hits it again.
Forget == /\ forgets < MaxForget /\ provS # {}
          /\ forgets' = forgets + 1
          /\ provS' = {} /\ served' = 0 /\ told' = None
          /\ genS' \in (IF Whole = "none" THEN {"owed"} ELSE {"owed", "whole"})
          /\ UNCHANGED <<envS, heldB, headB, provB, triedB, outB, statedS, statedB, peerS, peerB, heard, asked, toS, toB, regrants, resets, again, movedB>>
Env == Remove \/ Rotate \/ Regrant \/ Reset \/ Forget

\* ---- the stream, abstract ----
Takes(es) == IF Stub THEN {} ELSE es
ServeWhole == /\ Shared /\ VS = "whole" /\ (headB # E \/ ~(Takes(boxed) \subseteq heldB))
              /\ headB' = E /\ heldB' = heldB \cup Takes(boxed)
              /\ asked' = FALSE
              /\ UNCHANGED <<envS, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, toS, toB, regrants, resets, forgets, genS, again, movedB>>
\* the superseding entries of the newest proven epoch: the rotations past it, with the boxes they carry
ServeOutd == /\ Shared /\ VS = "outd"
             /\ LET got == Takes({e \in rboxed : e > Best}) IN
                /\ (headB # E \/ served # E \/ ~(got \subseteq heldB))
                /\ headB' = E /\ served' = E /\ heldB' = heldB \cup got
                /\ asked' = IF headB # E \/ ~(got \subseteq heldB) THEN FALSE ELSE asked
             /\ UNCHANGED <<envS, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, heard, toS, toB, regrants, resets, forgets, genS, again, movedB>>
\* lost access: B, knowing the head is past what it holds, drops its secrets
Drop == /\ heldB # {} /\ headB \notin heldB
        /\ heldB' = {} /\ provB' = {x \in provB : x[1] = "C"} /\ triedB' = {x \in triedB : x[1] = "C"}
        /\ again' = {x \in again : x[1] = "C"}
        /\ asked' = FALSE
        /\ UNCHANGED <<envS, headB, provS, outB, statedS, statedB, peerS, peerB, told, served, heard, toS, toB, regrants, resets, forgets, genS, movedB>>

\* ---- statements: each side states its verdict as it moves ----
StateS == /\ statedS # Stmt(VS) /\ Len(toB) < Cap
          /\ toB' = Append(toB, [t |-> "open", v |-> Stmt(VS)]) /\ statedS' = Stmt(VS)
          /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, outB, statedB, peerS, peerB, told, served, heard, asked, toS, regrants, resets, forgets, genS, again, movedB>>
StateB == /\ statedB # Stmt(VB) /\ Len(toS) < Cap
          /\ toS' = Append(toS, [t |-> "open", v |-> Stmt(VB)]) /\ statedB' = Stmt(VB)
          /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, outB, statedS, peerS, peerB, told, served, heard, asked, toB, regrants, resets, forgets, genS, again, movedB>>

\* ---- tests: every credential held and not proven, whatever is open ----
HitB == /\ outB = None /\ Len(toS) < Cap
        /\ \E c \in Untested : toS' = Append(toS, [t |-> "hit", c |-> c]) /\ outB' = c
        /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, statedS, statedB, peerS, peerB, told, served, heard, asked, toB, regrants, resets, forgets, genS, again, movedB>>

\* ---- heads ----
TellHead == /\ told # <<E, cv>> /\ AnswersHead /\ Len(toB) < Cap
            /\ IF HM = "notWhole" THEN VS # "whole" \/ peerS # "open" ELSE VS = "closed"
            /\ toB' = Append(toB, [t |-> "moved"]) /\ told' = <<E, cv>>
            /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, served, heard, asked, toS, regrants, resets, forgets, genS, again, movedB>>
AskHead == /\ ~asked /\ AskDue /\ outB = None /\ Untested = {} /\ Len(toS) < Cap
           /\ toS' = Append(toS, [t |-> "head"]) /\ asked' = TRUE /\ movedB' = (IF Ask = "claimsMoved" THEN "no" ELSE movedB)
           /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, toB, regrants, resets, forgets, genS, again>>
\* the head move told leaves the record once a Head answered after it is tested at
Followed == /\ movedB = "heard" /\ outB = None /\ Untested = {}
            /\ movedB' = "no"
            /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, asked, toS, toB, regrants, resets, forgets, genS, again>>
\* a proof shown anew that no test can Hit goes
Unhit == /\ again \ Tests # {}
         /\ provB' = provB \ (again \ Tests) /\ again' = again \cap Tests
         /\ UNCHANGED <<envS, heldB, headB, provS, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, asked, toS, toB, regrants, resets, forgets, genS, movedB>>

\* ---- receives ----
RecvS == /\ toS # <<>> /\ toS' = Tail(toS)
         /\ LET m == Head(toS) IN
            CASE m.t = "open" ->
                   /\ peerS' = m.v
                   /\ provS' = IF PeerCloses /\ m.v = "closed" THEN {} ELSE provS
                   /\ UNCHANGED toB
              [] m.t = "hit" ->
                   LET ok == IF m.c[1] = "P" THEN m.c[2] <= E /\ m.c[2] >= SrcFrom ELSE granted /\ m.c[2] = E IN
                   /\ provS' = IF ok THEN provS \cup {m.c} ELSE provS
                   /\ toB' = Append(toB, [t |-> "ans", c |-> m.c, ok |-> ok])
                   /\ UNCHANGED peerS
              [] m.t = "head" ->
                   /\ toB' = Append(toB, [t |-> "headans", h |-> IF AnswersHead THEN E ELSE 0])
                   /\ UNCHANGED <<peerS, provS>>
         /\ UNCHANGED <<envS, heldB, headB, provB, triedB, outB, statedS, statedB, peerB, told, served, heard, asked, regrants, resets, forgets, genS, again, movedB>>
RecvB == /\ toB # <<>> /\ toB' = Tail(toB)
         /\ LET m == Head(toB) IN
            CASE m.t = "open" ->
                   /\ peerB' = m.v
                   /\ IF PeerCloses /\ m.v = "closed" THEN provB' = {} /\ triedB' = {} /\ again' = {} ELSE UNCHANGED <<provB, triedB, again>>
                   /\ UNCHANGED <<outB, heard, asked, movedB>>
              [] m.t = "ans" ->
                   /\ outB' = None /\ triedB' = triedB \cup {m.c}
                   /\ provB' = IF m.ok /\ AdmB(m.c) THEN provB \cup {m.c} ELSE provB \ {m.c}   \* a proof refused goes
                   /\ again' = again \ {m.c}
                   /\ UNCHANGED <<peerB, heard, asked, movedB>>
              [] m.t = "moved" ->
                   /\ asked' = FALSE /\ movedB' = (IF Ask \in {"moved", "movedAnswered", "claimsMoved"} THEN "told" ELSE "no")
                   /\ UNCHANGED <<peerB, provB, triedB, outB, heard, again>>
              [] m.t = "headans" ->
                   /\ heard' = IF m.h = 0 THEN heard ELSE m.h
                   /\ movedB' = (IF movedB = "told" /\ MovedKept THEN (IF Ask = "moved" THEN "heard" ELSE "no") ELSE movedB)
                   /\ UNCHANGED <<peerB, provB, triedB, outB, asked, again>>
              [] m.t = "gen" ->
                   /\ triedB' = {} /\ asked' = FALSE
                   /\ provB' = IF ReHit = "shown" THEN provB \cap m.pr ELSE provB
                   /\ again' = IF ReHit = "kept" THEN again \cup (provB \ m.pr) ELSE again
                   /\ UNCHANGED <<peerB, outB, heard, movedB>>
              [] m.t = "whole" ->       \* every shown credential: no new entry, nothing tested anew
                   UNCHANGED <<peerB, provB, triedB, outB, heard, asked, again, movedB>>
         /\ genS' = CASE Head(toB).t = "gen" -> "acked"
                      [] Head(toB).t = "whole" -> IF Whole = "passes" THEN "after" ELSE "owed"
                      [] OTHER -> genS
         /\ UNCHANGED <<envS, heldB, headB, provS, statedS, statedB, peerS, told, served, toS, regrants, resets, forgets>>

SendWhole == /\ genS = "whole" /\ Len(toB) < Cap
             /\ toB' = Append(toB, [t |-> "whole"]) /\ genS' = "wholesent"
             /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, asked, toS, regrants, resets, forgets, again, movedB>>
SendGen == /\ genS \in {"owed", "after"} /\ ~In(toB, "gen") /\ Len(toB) < Cap
           /\ toB' = Append(toB, [t |-> "gen", pr |-> provS])
           /\ UNCHANGED <<envS, heldB, headB, provS, provB, triedB, outB, statedS, statedB, peerS, peerB, told, served, heard, asked, toS, regrants, resets, forgets, genS, again, movedB>>

Proto == SendWhole \/ Unhit \/ Followed \/ SendGen \/ ServeWhole \/ ServeOutd \/ Drop \/ StateS \/ StateB \/ HitB \/ TellHead \/ AskHead \/ RecvS \/ RecvB
Next == Env \/ Proto
Spec == Init /\ [][Next]_vars /\ WF_vars(Proto)

Quiet == ~ENABLED Proto
Safe == (VS = "whole" => granted) /\ heldB \subseteq boxed
Good == Quiet => /\ granted => ((Stub \/ E \in heldB) /\ headB = E /\ VS = "whole" /\ VB = "whole" /\ Shared)
                 /\ (~granted /\ \E e \in heldB : e >= SrcFrom) => headB = E   \* an epoch S holds: it serves what supersedes it
                 /\ peerS = Stmt(VB) /\ peerB = Stmt(VS)
Live == []<>Quiet
=============================================================================
