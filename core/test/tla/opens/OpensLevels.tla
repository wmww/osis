---------------------------- MODULE OpensLevels ----------------------------
(* notes/opens-verdict-design.md, levels: the verdict over a sync and a read
   keyset. One sharing point P; a source S holding every epoch of both and
   writing P's roles; a holder B at read, lowered to sync, removed, granted
   again at either, raised, each keyset rotated on its own.
   Atomic: a Hit and its answer are one step (an insert at both ends),
   statements are read as they stand, a Head ask and its answer are one step.
   Orders, loss and crossings are OpensVerdict's.
   P's thing unit is shared in the reader class while B holds a read secret and
   the open is at read at both, in the stub class (role entries alone) while B
   holds none. B may stop following P and follow it again, holding nothing.
   Whole service of either gives B the boxes put for it; outdated
   service the boxes of the rotations past each proven epoch and, beside a
   proven claim key, the boxes put for it.
   Checked: the reader class is served whole only to a reader and the stub class
   only to a holder (Safe); at rest a reader holds both heads with both levels
   whole, a holder at sync holds the sync head and no read secret, a removed one
   holds nothing (Good); the protocol always comes to rest (Live). *)
EXTENDS Naturals

CONSTANTS MaxE, MaxGrant,
          MaxForget, \* how often B stops following P and follows it again, holding nothing of it
          Rule,   \* "level" (the design: a unit is served by a credential of the level it needs or above)
                  \* | "blind" (any proven credential of the head serves every unit whole)
                  \* | "slot" (a proven read proof alone decides the service, the sync proofs beside it ignored)
          MarkOf, \* the served mark: "service" (the heads and the proven set: what decides the union served) | "heads" (the heads alone)
          HMClosed, \* a head move is also told where the peer states P closed
          HM      \* a head move is told: "noneWhole" (no proven credential is of the head) | "levelNotWhole" (some level is not served whole)

VARIABLES Es, Er, role, boxS, boxR, rboxS, rboxR, cv, \* S: heads; B's role; epochs boxed to B, by a rotation; claim version
          heldS, heldR, hS, hR,                      \* B: epochs held, heads known
          provS, provB, served, told, heard, asked, grants, forgets

envS == <<Es, Er, role, boxS, boxR, rboxS, rboxR, cv>>
vars == <<envS, heldS, heldR, hS, hR, provS, provB, served, told, heard, asked, grants, forgets>>

P(e) == <<"P", e>>
R(e) == <<"R", e>>
C(e) == <<"C", e>>
Has(set, k) == \E x \in set : x[1] = k
Mark == IF MarkOf = "heads" THEN <<Es, Er, {}>> ELSE <<Es, Er, provS>>

\* ---- S's verdict ----
ReadWholeS == R(Er) \in provS
AnyHeadS == P(Es) \in provS \/ C(Es) \in provS \/ R(Er) \in provS
SyncWholeS == CASE Rule = "slot" -> IF Has(provS, "R") THEN ReadWholeS ELSE AnyHeadS
                [] OTHER -> AnyHeadS
ReaderWholeS == IF Rule = "blind" THEN AnyHeadS ELSE ReadWholeS
OpenS == provS # {} /\ ~(~AnyHeadS /\ role = "none" /\ served = Mark)   \* not served out
AtReadS == OpenS /\ Has(provS, "R")
AnswersHead == role # "none" \/ OpenS

\* ---- B's verdict ----
Adm(x) == CASE x[1] = "P" -> x[2] \in heldS [] x[1] = "R" -> x[2] \in heldR [] OTHER -> TRUE
pB == {x \in provB : Adm(x)}
OpenB == pB # {}
AtReadB == Has(pB, "R")
WholeB == P(hS) \in pB \/ C(hS) \in pB \/ R(hR) \in pB
ReadWholeB == R(hR) \in pB

Shared == OpenS /\ OpenB
Reader == heldR # {} /\ AtReadS /\ AtReadB    \* the thing unit in the reader class at both
StubC == heldR = {}                           \* B names it in the stub class
Tests == {P(e) : e \in heldS} \cup {R(e) : e \in heldR}
         \cup (IF heard # 0 /\ heard \notin heldS THEN {C(heard)} ELSE {})
Ok(c) == CASE c[1] = "P" -> c[2] <= Es [] c[1] = "R" -> c[2] <= Er [] OTHER -> role # "none" /\ c[2] = Es

Init == /\ Es = 1 /\ Er = 1 /\ role = "read" /\ boxS = {1} /\ boxR = {1} /\ rboxS = {} /\ rboxR = {} /\ cv = 0
        /\ heldS = {1} /\ heldR = {1} /\ hS = 1 /\ hR = 1
        /\ provS = {} /\ provB = {} /\ served = <<0, 0, {}>> /\ told = <<1, 1, 0>> /\ heard = 0 /\ asked = FALSE /\ grants = 0 /\ forgets = 0

\* ---- what S's users do ----
RotS == /\ Es < MaxE /\ Es' = Es + 1
        /\ boxS' = IF role # "none" THEN boxS \cup {Es + 1} ELSE boxS
        /\ rboxS' = IF role # "none" THEN rboxS \cup {Es + 1} ELSE rboxS
        /\ UNCHANGED <<Er, role, boxR, rboxR, cv, heldS, heldR, hS, hR, provS, provB, served, told, heard, asked, grants, forgets>>
RotR == /\ Er < MaxE /\ Er' = Er + 1
        /\ boxR' = IF role = "read" THEN boxR \cup {Er + 1} ELSE boxR
        /\ rboxR' = IF role = "read" THEN rboxR \cup {Er + 1} ELSE rboxR
        /\ UNCHANGED <<Es, role, boxS, rboxS, cv, heldS, heldR, hS, hR, provS, provB, served, told, heard, asked, grants, forgets>>
Lower == /\ role = "read" /\ Er < MaxE
         /\ role' = "sync" /\ Er' = Er + 1
         /\ UNCHANGED <<Es, boxS, boxR, rboxS, rboxR, cv, heldS, heldR, hS, hR, provS, provB, served, told, heard, asked, grants, forgets>>
Remove == /\ role # "none" /\ Es < MaxE /\ (role = "read" => Er < MaxE)
          /\ role' = "none" /\ Es' = Es + 1 /\ Er' = IF role = "read" THEN Er + 1 ELSE Er
          /\ UNCHANGED <<boxS, boxR, rboxS, rboxR, cv, heldS, heldR, hS, hR, provS, provB, served, told, heard, asked, grants, forgets>>
Grant(r) == /\ grants < MaxGrant
            /\ \/ role = "none"
               \/ role = "sync" /\ r = "read"
            /\ role' = r /\ cv' = cv + 1 /\ grants' = grants + 1
            /\ boxS' = boxS \cup {Es}
            /\ boxR' = IF r = "read" THEN boxR \cup {Er} ELSE boxR
            /\ UNCHANGED <<Es, Er, rboxS, rboxR, heldS, heldR, hS, hR, provS, provB, served, told, heard, asked, forgets>>
Env == RotS \/ RotR \/ Lower \/ Remove \/ Grant("sync") \/ Grant("read")

\* ---- the protocol ----
Hit == \E c \in Tests \ provB :
         /\ Ok(c)
         /\ provS' = provS \cup {c} /\ provB' = provB \cup {c}
         /\ UNCHANGED <<envS, heldS, heldR, hS, hR, served, told, heard, asked, grants, forgets>>
\* B takes a set of boxes only where it reaches the head it then knows
Take(held, es, head) == IF head \in es THEN held \cup es ELSE held
Serve == /\ Shared /\ (Reader \/ StubC)
         /\ LET whole == IF Reader THEN ReaderWholeS ELSE SyncWholeS
                useS == ~(Rule = "slot" /\ Has(provS, "R"))    \* "slot": the read proof alone serves
                oS == (IF useS THEN {e \in rboxS : \E x \in provS : x[1] = "P" /\ e > x[2]} ELSE {})
                      \cup (IF useS /\ Has(provS, "C") THEN boxS ELSE {})
                oR == {e \in rboxR : \E x \in provS : x[1] = "R" /\ e > x[2]}
                      \cup (IF useS /\ Has(provS, "C") THEN boxR ELSE {})
                nS == IF whole THEN Take(heldS, boxS, Es) ELSE Take(heldS, oS, Es)
                nR == IF whole THEN Take(heldR, boxR, Er) ELSE Take(heldR, oR, Er)
                nhS == IF whole \/ (useS /\ (Has(provS, "P") \/ Has(provS, "C"))) THEN Es ELSE hS
                nhR == IF whole \/ Has(provS, "R") THEN Er ELSE hR
                change == <<nS, nR, nhS, nhR>> # <<heldS, heldR, hS, hR>>
            IN /\ change \/ (~whole /\ served # Mark)
               /\ heldS' = nS /\ heldR' = nR /\ hS' = nhS /\ hR' = nhR
               /\ served' = IF whole THEN served ELSE Mark
               /\ asked' = IF change THEN FALSE ELSE asked
         /\ UNCHANGED <<envS, provS, provB, told, heard, grants, forgets>>
\* lost access: B, knowing a head is past what it holds, drops those secrets
DropR == /\ heldR # {} /\ hR \notin heldR
         /\ heldR' = {} /\ provB' = {x \in provB : x[1] # "R"} /\ asked' = FALSE
         /\ UNCHANGED <<envS, heldS, hS, hR, provS, served, told, heard, grants, forgets>>
DropS == /\ heldS # {} /\ hS \notin heldS
         /\ heldS' = {} /\ provB' = {x \in provB : x[1] # "P"} /\ asked' = FALSE
         /\ UNCHANGED <<envS, heldR, hS, hR, provS, served, told, heard, grants, forgets>>
Tell == /\ told # <<Es, Er, cv>> /\ AnswersHead
        /\ \/ IF HM = "noneWhole" THEN ~AnyHeadS ELSE ~(AnyHeadS /\ (Has(provS, "R") => ReadWholeS))
           \/ HMClosed /\ ~OpenB
        /\ told' = <<Es, Er, cv>> /\ asked' = FALSE
        /\ UNCHANGED <<envS, heldS, heldR, hS, hR, provS, provB, served, heard, grants, forgets>>
Ask == /\ ~asked /\ ~WholeB /\ ~(\E c \in Tests \ provB : Ok(c))
       /\ asked' = TRUE /\ heard' = IF AnswersHead THEN Es ELSE heard
       /\ UNCHANGED <<envS, heldS, heldR, hS, hR, provS, provB, served, told, grants, forgets>>

\* B stops following P and follows it again: it holds nothing of P and no proof, and tests anew
ForgetB == /\ forgets < MaxForget /\ provB # {}
           /\ forgets' = forgets + 1
           /\ heldS' = {} /\ heldR' = {} /\ provB' = {} /\ heard' = 0 /\ asked' = FALSE
           /\ UNCHANGED <<envS, hS, hR, provS, served, told, grants>>

Proto == Hit \/ Serve \/ DropR \/ DropS \/ Tell \/ Ask
Next == Env \/ ForgetB \/ Proto
Spec == Init /\ [][Next]_vars /\ WF_vars(Proto)

Quiet == ~ENABLED Proto
Safe == /\ (Reader /\ ReaderWholeS) => role = "read"
        /\ SyncWholeS => role # "none"
Good == Quiet => /\ role = "read" => (Es \in heldS /\ Er \in heldR /\ ReadWholeS /\ ReadWholeB /\ Shared)
                 /\ role = "sync" => (Es \in heldS /\ heldR = {} /\ SyncWholeS /\ WholeB /\ Shared)
                 /\ role = "none" => (heldS = {} /\ heldR = {})
Live == []<>Quiet
=============================================================================
