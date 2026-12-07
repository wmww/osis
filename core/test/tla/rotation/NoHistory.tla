------------------------------ MODULE NoHistory ------------------------------
(* Grants without history (notes/history-less-grant.md): such a grant is a  *)
(* read rotation at the grant whose history box carries no earlier         *)
(* secret. One thing, one key role. Admins rotate, grant, re-seal, remove    *)
(* and rotate where a current epoch's floor is below a holder's (Merge);    *)
(* readers only add history. NoHistTo are                                    *)
(* granted without history (m: removed, then re-added without history),     *)
(* HistTo with history (one in NoHistTo too: showing history later).        *)
(* The rule (Rule = "full"): each history entry at e writes a floor; a node  *)
(* reads e's floor as the greatest the entries at e it opens write, at most *)
(* e's n (only a holder of e's secret writes one); none opened: unknown (0  *)
(* for boxing and Current, no carry into e). Such a grant's floor is its n; *)
(* any other honest rotation's, the greatest floor among its rotator and the  *)
(* holders it boxes (from their grants). A history entry at e carries f    *)
(* only when f's floor is at least e's and at least the floor of e's rotator  *)
(* (unknown without e's rotation commit: the greatest of the holders').    *)
(* A party's floor is its newest grant's: n without history; with history, *)
(* its author's floor. A holder is boxed (rotation, grant, re-seal) at e    *)
(* only when e's floor is at least its floor. An epoch some held rotation  *)
(* lists but may not carry is dropped; a grant with history boxes the      *)
(* grantee at each dropped epoch it holds, and any holder of a dropped     *)
(* epoch boxes it to a holder allowed it that the holder cannot open from   *)
(* the live boxes (the tip add). Each entry at e also carries the roles     *)
(* secret of every earlier epoch its writer knows one of (Roles), whatever *)
(* the carry rule says; a role commit's roles.0, keys.0 and secrets.0 parts *)
(* and wrap are under the roles secret of its wrap epoch, so a holder of a *)
(* roles secret holds the role commits wrapped there. m's re-add also      *)
(* boxes m at each epoch its removal's rotation listed (a new node of a    *)
(* member opens what its other nodes do).                                   *)
(* Hostile parties (a writer, history-less or not) rotate with any listing  *)
(* of the epochs they know of and any floor; the rest of their rotation     *)
(* follows the rules from that keyset (what else a holder hands out is its  *)
(* own to hand); they put entries with any floor at epochs whose secret     *)
(* they hold. A hostile history-less admin grants Accomp with history.      *)
(* Controls: "old" (no floor: adds, grants, re-seals and rotations carry any *)
(* earlier secret, boxing ignores grants without history), "nocarry" (the carry rule   *)
(* off), "nofloor" (the boxing rule off), "oldadd" (the History add as   *)
(* before: any earlier secret; the rest as the rule), "norotator" (the carry *)
(* rule judges e's floor alone), "nogfloor" (a grant with history gives     *)
(* floor 0 whoever writes it), "anyfloor" (a floor put by a party lacking  *)
(* the epoch's secret counts, as one in a keyset would), "nocap" (a floor  *)
(* above n counts), "noreadd" (m's re-add boxes only at its own epoch); Roles *)
(* FALSE (entries carry no roles secrets).                                  *)
(* Commits arrive in any order a node can read them: wrapped under an epoch *)
(* it holds, boxing it, granting it, or under an epoch whose roles secret *)
(* a grant without history it holds carries.                               *)
(* Box removal is observed-remove: a rotation removes the boxes it holds at *)
(* the epochs its history box carries. Know(x): every secret x ever opens  *)
(* (all boxes and entries ever written); Fresh(x): what a new node of x     *)
(* opens from the live state.                                               *)
EXTENDS Naturals, FiniteSets

CONSTANTS Rule, Roles, Admins, Readers, NoHistTo, HistTo, RemoveM, MaxRot, MaxMerge, MaxDue, MaxC,
          Hostile, Accomp, MaxHostile, MaxHostileF, HiF

M == "m"
InitH == Admins \cup Readers \cup (IF RemoveM THEN {M} ELSE {})
Parties == InitH \cup NoHistTo \cup HistTo
Honest == Parties \ (Hostile \cup Accomp)
\* the rule, or one of its parts off that adds to the floor rules (the rest are older controls)
RuleOn == Rule \in {"full", "norotator", "nogfloor", "anyfloor", "nocap", "noreadd"}

Base == [ep |-> FALSE, n |-> 0, floor |-> 0, nohist |-> FALSE, by |-> "a", lists |-> {},
         ents |-> {}, boxes |-> {}, unbox |-> {}, names |-> {}, knows |-> {}, rm |-> "",
         gr |-> "", hist |-> FALSE, wraps |-> {}]
\* an entry: <<epoch it is at, the secrets it carries, the floor it writes, the roles secrets it carries>>
E0 == [Base EXCEPT !.ep = TRUE, !.boxes = {<<x, 0>> : x \in InitH}, !.ents = {<<0, {}, 0, {}>>}, !.wraps = {0}]

VARIABLES C,      \* commit id -> commit (a rotation is an epoch, its id the epoch's)
          held,   \* node -> commit ids it holds
          nrot, nmerge, ndue, nhostile, nhostilef
vars == <<C, held, nrot, nmerge, ndue, nhostile, nhostilef>>

Ids == DOMAIN C
EIds == {i \in Ids : C[i].ep}
K == Cardinality(Ids) + 1
Max(S) == CHOOSE x \in S : \A y \in S : y <= x
Min(S) == CHOOSE x \in S : \A y \in S : x <= y

\* ---- secrets ----------------------------------------------------------------
RECURSIVE Close(_, _, _)
Close(S, E, k) == LET T == S \cup UNION {y[2] : y \in {z \in E : z[1] \in S}}
                  IN IF T = S \/ k = 0 THEN T ELSE Close(T, E, k - 1)
EntsIn(I) == UNION {C[i].ents : i \in I}
BoxesIn(x, I) == {b[2] : b \in {bb \in UNION {C[i].boxes : i \in I} : bb[1] = x}}
Removed(x, e, i) == \E j \in Ids : <<x, e, i>> \in C[j].unbox
LiveTo(x) == {e \in EIds : \E i \in Ids : <<x, e>> \in C[i].boxes /\ ~Removed(x, e, i)}

\* what node v opens from what it holds
Sec(v) == Close(BoxesIn(v, held[v]), EntsIn(held[v]), K)
\* every secret x ever obtains (any box or entry ever written: conservative)
Know(x) == Close(BoxesIn(x, Ids), EntsIn(Ids), K)
\* what a new node of x opens from the live state
Fresh(x) == Close(LiveTo(x), EntsIn(Ids), K)


\* ---- rosters ----------------------------------------------------------------
RmHeld(v, x) == \E i \in held[v] : C[i].rm = x
GrHeld(v, x) == \E i \in held[v] : C[i].gr = x
Holders(v) == {x \in InitH : ~RmHeld(v, x) \/ GrHeld(v, x)} \cup {x \in Parties \ InitH : GrHeld(v, x)}
Departed(v) == {x \in Parties : RmHeld(v, x)} \ Holders(v)
GrantsOf(v, x) == {i \in held[v] : C[i].gr = x}
\* a grant's floor: without history, its n; with history, its author's floor (one level: authors are granted
\* without history or not at all)
AuthFloor(v, y) == LET gs == GrantsOf(v, y) IN IF gs = {} THEN 0 ELSE Min({IF C[i].nohist THEN C[i].n ELSE 0 : i \in gs})
GFloor(v, i) == IF C[i].nohist THEN C[i].n ELSE IF Rule = "nogfloor" THEN 0 ELSE AuthFloor(v, C[i].by)
\* x's floor at v: its newest grant's (here the least: a party is granted without history once, and with
\* history at most once, after)
FloorOf(v, x) ==
  IF Rule = "old" \/ Rule = "nofloor" THEN 0
  ELSE LET gs == GrantsOf(v, x) IN IF gs = {} THEN 0 ELSE Min({GFloor(v, i) : i \in gs})
Allowed(v, x, fl) == fl >= FloorOf(v, x)
\* e's floor as v reads it: the greatest the entries at e it opens write, at most e's n ("nocap":
\* as written); none opened: unknown (0 for boxing and Current; no carry into e)
FlW(v, e) == {y[3] : y \in {z \in EntsIn(held[v]) : z[1] = e /\ (e \in Sec(v) \/ Rule = "anyfloor")}}
FlKnown(v, e) == FlW(v, e) # {}
Fl(v, e) == IF ~FlKnown(v, e) THEN 0
            ELSE LET w == Max(FlW(v, e)) IN IF Rule = "nocap" \/ w <= C[e].n THEN w ELSE C[e].n
\* e's rotator's floor: by its rotation commit's author; without it, the greatest of the holders'
RotatorFl(v, e) == IF e \in held[v] THEN FloorOf(v, C[e].by) ELSE Max({FloorOf(v, x) : x \in Holders(v)} \cup {0})
\* f may be carried in an entry of floor fl at an epoch whose rotator's floor is mk
CarryNew(v, f, fl, mk) == Rule = "old" \/ Rule = "nocarry"
                          \/ (Fl(v, f) >= fl /\ (Rule = "norotator" \/ Fl(v, f) >= mk))
\* ... at held epoch e: never where e's floor is unknown
CarryAt(v, f, e) == Rule = "old" \/ Rule = "nocarry" \/ (FlKnown(v, e) /\ CarryNew(v, f, Fl(v, e), RotatorFl(v, e)))

\* ---- epochs at a node ---------------------------------------------------------
\* established: held, and where v holds its secret, the removals it names held
Est(v) == {e \in held[v] \cap EIds : e \in Sec(v) => C[e].names \subseteq held[v]}
\* current: as the spec, less the epochs below v's own floor (v is never boxed them: held, their
\* commits show only an epoch whose superseding chain v cannot read, e.g. a re-added m's removal)
Cur(v) == {e \in Est(v) : (~RuleOn \/ Allowed(v, v, Fl(v, e))) /\ ~\E f \in Est(v) : e \in C[f].lists}
Unsup(v) == {e \in held[v] \cap EIds : ~\E f \in held[v] \cap EIds : e \in C[f].lists}
Mine(v) == Sec(v) \cap Est(v)
\* what v, from what it holds, sees x open from the live boxes (a box removal counts once its
\* rotation is established)
ViewFresh(v, x) ==
  Close({e \in EIds : \E i \in held[v] : <<x, e>> \in C[i].boxes
                       /\ ~\E j \in Est(v) : <<x, e, i>> \in C[j].unbox},
        EntsIn(held[v]), K)
Covers(v, e) == e \in Sec(v) /\ Departed(v) \subseteq C[e].knows
\* due: a current epoch misses a departure v knows; one whose secret v lacks is judged by order,
\* the model's order being the order of making (made without it, it cannot cover it)
Due(v) == Departed(v) # {} /\ \E e \in Cur(v) : ~(Departed(v) \subseteq C[e].knows)
ListedAt(v, e) == UNION {y[2] : y \in {z \in EntsIn(held[v]) : z[1] = e}}
\* epochs a held rotation lists but may not carry
Dropped(v) == {f \in Mine(v) : \E e \in held[v] \cap EIds : f \in C[e].lists /\ ~CarryAt(v, f, e)}
\* the superset entry a grant or re-seal writes at e (only what is listed where e is blocked)
Superset(v, e) == ListedAt(v, e) \cup
  IF Covers(v, e) THEN {f \in Mine(v) \ Cur(v) : C[f].n < C[e].n /\ CarryAt(v, f, e)} ELSE {}

\* a commit is valid at v once v holds its author's grant (validity reads the author's role)
Valid(v, i) == C[i].by \in InitH \/ C[i].by = v \/ GrHeld(v, C[i].by)
\* the roles secrets v holds: of each epoch whose secret it holds, and those the entries it opens carry
Rk(v) == Sec(v) \cup UNION {y[4] : y \in {z \in EntsIn(held[v]) : z[1] \in Sec(v)}}
\* the roles secrets an entry v writes at an epoch of n carries: every earlier one it holds
RolesBelow(v, n) == IF Roles THEN {f \in Rk(v) : C[f].n < n} ELSE {}
RolesListed(v, e) == UNION {y[4] : y \in {z \in EntsIn(held[v]) : z[1] = e}}
\* every commit here is a role commit (roles.0, keys.0, secrets.0 parts: under the roles secret of
\* its wrap epoch): readable under a roles secret, or by a box or grant to v
Readable(v, i) ==
  /\ Valid(v, i)
  /\ \/ C[i].wraps \cap Rk(v) # {}
     \/ \E b \in C[i].boxes : b[1] = v
     \/ C[i].gr = v

Add(c) == LET id == Cardinality(Ids)
          IN /\ C' = [i \in Ids \cup {id} |-> IF i = id THEN c ELSE C[i]]
             /\ held' = [held EXCEPT ![c.by] = @ \cup {id}]

\* a rotation by v listing ls, of n and floor fl; nh: a grant to gr without history; rm: a removal
Rot(v, ls, n, fl, nh, gr, rm) ==
  LET id == Cardinality(Ids)
      carry == IF nh THEN {} ELSE {f \in Mine(v) : CarryNew(v, f, fl, FloorOf(v, v))}
      hs == ((Holders(v) \ {rm}) \cup (IF gr = "" THEN {} ELSE {gr}))
      boxed == {x \in hs : x = gr \/ x = v \/ Allowed(v, x, fl)}
      names == {i \in held[v] : C[i].rm # ""}
      \* m's re-add: a box at each epoch its removal's rotation (held whole) listed that v opens
      readd == IF gr = M /\ Rule # "noreadd" THEN UNION {C[i].lists \cap Sec(v) : i \in {j \in held[v] : C[j].rm = M}} ELSE {}
  IN [Base EXCEPT !.ep = TRUE, !.n = n, !.floor = fl, !.nohist = nh, !.by = v, !.lists = ls,
        !.ents = {<<id, carry, fl, RolesBelow(v, n)>>}, !.boxes = {<<x, id>> : x \in boxed} \cup {<<M, e>> : e \in readd},
        \* the boxes it holds at the epochs it carries
        !.unbox = UNION {{<<b[1], b[2], i>> : b \in {bb \in C[i].boxes : bb[2] \in carry}} : i \in held[v]},
        !.names = names, !.knows = Departed(v) \cup (IF rm = "" THEN {} ELSE {rm}),
        !.rm = rm, !.gr = gr,
        !.wraps = ls \cap Sec(v)]
\* an honest rotation's floor: a grant without history's n; else the greatest floor among its rotator and the holders it
\* boxes, at most n
NewRot(v, nh, gr, rm) ==
  LET ls == Cur(v) \cup Unsup(v)
      n == Max({C[e].n : e \in ls}) + 1
      fl == Max({FloorOf(v, x) : x \in {v} \cup (Holders(v) \ {rm})})
  IN Rot(v, ls, n, IF nh THEN n ELSE IF fl < n THEN fl ELSE n, nh, gr, rm)

MayRotate(v) == v \in Admins /\ v \in Holders(v) /\ Sec(v) # {}
Granted(x) == \E i \in Ids : C[i].gr = x
HistGranted(x) == \E i \in Ids : C[i].gr = x /\ C[i].hist
NoHistGranted(x) == \E i \in Ids : C[i].gr = x /\ C[i].nohist

\* ---- actions ----------------------------------------------------------------
Rotate(v) == /\ MayRotate(v) /\ nrot < MaxRot
             /\ Add(NewRot(v, FALSE, "", "")) /\ nrot' = nrot + 1 /\ UNCHANGED <<nmerge, ndue, nhostile, nhostilef>>
\* a rotates while it holds a fork (any rotation lists every current epoch)
\* a low floor: a current epoch below a holder's floor (the boxing rule bars its re-seal there)
\* (once v establishes every epoch it holds unsuperseded: else it may be missing a removal one names)
LowDue(v) == MayRotate(v) /\ Unsup(v) \subseteq Est(v) /\ \E e \in Cur(v), x \in Holders(v) : Fl(v, e) < FloorOf(v, x)
\* the rotation a low floor makes due (a merge of every current epoch)
Merge(v) == /\ LowDue(v) /\ nmerge < MaxMerge
            /\ Add(NewRot(v, FALSE, "", "")) /\ nmerge' = nmerge + 1 /\ UNCHANGED <<nrot, ndue, nhostile, nhostilef>>
\* the knowing re-key: a current epoch misses a departure v knows (Due)
DueRot(v) == /\ MayRotate(v) /\ Due(v) /\ ndue < MaxDue
             /\ Add(NewRot(v, FALSE, "", "")) /\ ndue' = ndue + 1 /\ UNCHANGED <<nrot, nmerge, nhostile, nhostilef>>
\* a grant without history (m: its re-add, by a node holding its removal)
NoHistGrant(v, x) ==
  /\ MayRotate(v) /\ x \in NoHistTo /\ ~NoHistGranted(x)
  /\ IF x = M THEN RmHeld(v, M) /\ M \notin Holders(v) ELSE x \notin Holders(v)
  /\ Add(NewRot(v, TRUE, x, "")) /\ UNCHANGED <<nrot, nmerge, ndue, nhostile, nhostilef>>
\* a grant with history: boxes at the current epochs v holds (with their superset entries) and
\* at each dropped epoch it holds (showing history later: after its grant without history); Accomp only by a hostile
\* party
HistGrant(v, x) ==
  /\ x \in HistTo /\ ~HistGranted(x)
  /\ IF x \in Accomp THEN v \in Hostile /\ v \in Holders(v) /\ Sec(v) # {} ELSE MayRotate(v)
  /\ (x \in NoHistTo => GrHeld(v, x))
  /\ LET cur == Cur(v) \cap Sec(v)
         at == cur \cup (IF RuleOn THEN Dropped(v) ELSE {})
     IN Add([Base EXCEPT !.by = v, !.gr = x, !.hist = TRUE, !.boxes = {<<x, e>> : e \in at},
               !.ents = {<<e, Superset(v, e), Fl(v, e), RolesBelow(v, C[e].n)>> : e \in cur}, !.wraps = cur])
  /\ UNCHANGED <<nrot, nmerge, ndue, nhostile, nhostilef>>
\* the removal of m, with its rotation
Remove(v) == /\ RemoveM /\ MayRotate(v) /\ M \in Holders(v) /\ ~\E i \in Ids : C[i].rm = M
             /\ Add(NewRot(v, FALSE, "", M)) /\ UNCHANGED <<nrot, nmerge, ndue, nhostile, nhostilef>>
\* a re-seal of a current holder lacking a box at a current epoch v holds
Reseal(v, x, e) ==
  /\ MayRotate(v) /\ x \in Holders(v) \ {v} /\ e \in Cur(v) \cap Sec(v)
  /\ ~\E i \in held[v] : <<x, e>> \in C[i].boxes
  /\ Allowed(v, x, Fl(v, e))
  /\ Add([Base EXCEPT !.by = v, !.boxes = {<<x, e>>}, !.ents = {<<e, Superset(v, e), Fl(v, e), RolesBelow(v, C[e].n)>>}, !.wraps = {e}])
  /\ UNCHANGED <<nrot, nmerge, ndue, nhostile, nhostilef>>
\* History add: a holder holding an established superseded secret that no entry at a current
\* epoch it holds lists, and that the carry rule lets in
AddMissing(v, e) == {f \in Mine(v) \ Cur(v) : C[f].n < C[e].n
                      /\ (Rule = "oldadd" \/ CarryAt(v, f, e))} \ ListedAt(v, e)
\* ... and the roles secrets no entry at e lists
AddRoles(v, e) == RolesBelow(v, C[e].n) \ RolesListed(v, e)
AddDue(v, e) == v \in Holders(v) /\ e \in Cur(v) /\ Covers(v, e) /\ (AddMissing(v, e) # {} \/ AddRoles(v, e) # {})
HistAdd(v, e) ==
  /\ AddDue(v, e)
  /\ Add([Base EXCEPT !.by = v, !.ents = {<<e, AddMissing(v, e), Fl(v, e), AddRoles(v, e)>>}, !.wraps = {e}])
  /\ UNCHANGED <<nrot, nmerge, ndue, nhostile, nhostilef>>
\* tip add: a holder of a dropped epoch boxes it to a holder allowed it that, as v sees it,
\* cannot open it from the live boxes
TipDue(v, x, t) == /\ RuleOn /\ v \in Holders(v) /\ x \in Holders(v) \ {v}
                   /\ t \in Dropped(v) /\ Allowed(v, x, Fl(v, t)) /\ t \notin ViewFresh(v, x)
TipAdd(v, x, t) ==
  /\ TipDue(v, x, t)
  /\ Add([Base EXCEPT !.by = v, !.boxes = {<<x, t>>}, !.wraps = Cur(v) \cap Sec(v)])
  /\ UNCHANGED <<nrot, nmerge, ndue, nhostile, nhostilef>>
\* the attacker: a hostile writer rotates listing any epochs it knows of, with any floor (read at
\* most n; "nocap": up to HiF above, read as written)
Known(v) == (held[v] \cap EIds) \cup UNION {C[e].lists : e \in held[v] \cap EIds}
HostileRot(h) ==
  /\ h \in Hostile /\ h \in Holders(h) /\ Sec(h) # {} /\ nhostile < MaxHostile
  /\ \E ls \in SUBSET Known(h) \ {{}} :
       LET n == Max({C[e].n : e \in ls}) + 1
       IN \E fl \in 0..(n + (IF Rule = "nocap" THEN HiF ELSE 0)) : Add(Rot(h, ls, n, fl, FALSE, "", ""))
  /\ nhostile' = nhostile + 1 /\ UNCHANGED <<nrot, nmerge, ndue, nhostilef>>

\* ... and puts an entry with any floor at an epoch whose secret it holds ("anyfloor": any epoch it
\* knows of, as a floor in a keyset any writer re-writes); it carries nothing (what it would hand is
\* its own to hand)
HostileFloor(h) ==
  /\ h \in Hostile /\ h \in Holders(h) /\ nhostilef < MaxHostileF
  /\ \E e \in (IF Rule = "anyfloor" THEN Known(h) ELSE Sec(h)) : \E fl \in 0..C[e].n :
       Add([Base EXCEPT !.by = h, !.ents = {<<e, {}, fl, {}>>}, !.wraps = {e}])
  /\ nhostilef' = nhostilef + 1 /\ UNCHANGED <<nrot, nmerge, ndue, nhostile>>

Deliver(v) == \E i \in Ids \ held[v] : Readable(v, i) /\ held' = [held EXCEPT ![v] = @ \cup {i}]
              /\ UNCHANGED <<C, nrot, nmerge, ndue, nhostile, nhostilef>>

Init == /\ C = [i \in {0} |-> E0]
        /\ held = [v \in Parties |-> IF v \in InitH THEN {0} ELSE {}]
        /\ nrot = 0 /\ nmerge = 0 /\ ndue = 0 /\ nhostile = 0 /\ nhostilef = 0

Next == \/ \E v \in Admins : Rotate(v) \/ Merge(v) \/ DueRot(v) \/ Remove(v)
                             \/ (\E x \in NoHistTo : NoHistGrant(v, x)) \/ (\E x \in HistTo : HistGrant(v, x))
                             \/ (\E x \in Parties, e \in EIds : Reseal(v, x, e))
        \/ \E h \in Hostile : HostileRot(h) \/ HostileFloor(h) \/ \E x \in Accomp : HistGrant(h, x)
        \/ \E v \in Parties, e \in EIds : HistAdd(v, e)
        \/ \E v \in Parties, x \in Parties, t \in EIds : TipAdd(v, x, t)
        \/ \E v \in Parties : Deliver(v)

Spec == Init /\ [][Next]_vars
\* the search bound on commits (a state at it is cut short: Settled needs nothing more due)
Bound == Cardinality(Ids) <= MaxC

\* ---- properties -------------------------------------------------------------
RECURSIVE AncC(_, _)
AncC(S, k) == LET T == S \cup UNION {C[f].lists : f \in S} IN IF T = S \/ k = 0 THEN T ELSE AncC(T, k - 1)
\* the epochs in e's causal past (its rotator held them: it listed them or what superseded them)
Anc(e) == AncC(C[e].lists, K)
Desc(e) == {f \in EIds : e \in Anc(f)}
NoHistOf(x) == CHOOSE i \in Ids : C[i].gr = x /\ C[i].nohist
RmC == CHOOSE i \in Ids : C[i].rm = M
HasRm == \E i \in Ids : C[i].rm = M
\* what the hostile parties obtain (what they may hand anyone)
HKnow == UNION {Know(y) : y \in Hostile \cup Accomp}

\* a holder granted without history (and never with) obtains no secret of an epoch in its grant's
\* causal past, by any path: none at all for a hostile one and what it grants with history; for an
\* honest one, none but what a hostile party holds (it may box anyone with that)
NoPast == /\ \A x \in (NoHistTo \ InitH) : NoHistGranted(x) /\ ~HistGranted(x) =>
               Know(x) \cap Anc(NoHistOf(x)) \subseteq (IF x \in Hostile THEN {} ELSE HKnow)
          /\ \A h \in Hostile \cap NoHistTo : NoHistGranted(h) /\ ~HistGranted(h) =>
               \A q \in Accomp : Know(q) \cap Anc(NoHistOf(h)) = {}
\* what honest writes alone hand x: boxes and entries in honest parties' commits
HonestIds == {i \in Ids : C[i].by \notin Hostile \cup Accomp}
KnowHonest(x) == Close(BoxesIn(x, HonestIds), EntsIn(HonestIds), K)
\* no honest box or entry hands a holder granted without history a secret of its grant's causal past,
\* whatever floors hostile parties write (the invariant floors.rs states)
HonestPast == \A x \in (NoHistTo \ InitH) : NoHistGranted(x) /\ ~HistGranted(x) => KnowHonest(x) \cap Anc(NoHistOf(x)) = {}
\* m obtains no epoch made knowing its removal (the removal's own included), before its re-add (the
\* re-add's causal past); a new node of m opens a subset (Fresh is within Know)
NoAbsence == RemoveM /\ HasRm =>
  Know(M) \cap ({RmC} \cup Desc(RmC)) \cap (IF NoHistGranted(M) THEN Anc(NoHistOf(M)) ELSE EIds) = {}
\* probe: nothing but the grant and what descends from it (fails where a concurrent grant's fork is
\* carried: content written beside the grant, not before it)
StrictNoPast == \A x \in (NoHistTo \ InitH) : NoHistGranted(x) /\ ~HistGranted(x) =>
                  Know(x) \subseteq {NoHistOf(x)} \cup Desc(NoHistOf(x))

\* settled: nothing an honest party would do is left (hostile parties may do nothing)
Settled == /\ \A v \in Honest : \A i \in Ids \ held[v] : ~Readable(v, i)
           /\ ~\E v \in Honest, e \in EIds : AddDue(v, e)
           /\ ~\E v \in Honest, x \in Parties, t \in EIds : TipDue(v, x, t)
           /\ ~\E v \in Admins, x \in Parties, e \in EIds :
                 MayRotate(v) /\ x \in Holders(v) \ {v} /\ e \in Cur(v) \cap Sec(v)
                 /\ ~\E i \in held[v] : <<x, e>> \in C[i].boxes /\ Allowed(v, x, Fl(v, e))
           /\ ~\E v \in Admins : LowDue(v)
           /\ ~\E v \in Admins : MayRotate(v) /\ Due(v)

\* honest holders by every commit
Final == ({x \in InitH : ~(x = M /\ HasRm) \/ Granted(x)} \cup {x \in Parties \ InitH : Granted(x)}) \ (Hostile \cup Accomp)
Full == {x \in Final : ~(x \in NoHistTo /\ NoHistGranted(x)) \/ HistGranted(x)}

\* settled: a holder with history (prior holders included) opens every epoch from the live state
PriorKeep == Settled => \A x \in Full : EIds \subseteq Fresh(x)
\* settled: a holder without history opens from the live state its grant and all that descends from it,
\* but an epoch whose own entry writes a floor below the grant's: made by a node not holding its grant
\* (beside it, though listing what descends from the grant: its history may open the past) or by a
\* hostile writer (accepted: a holder is never boxed below its floor; content written there never
\* reaches it)
Lowered(x) == {e \in EIds : \E y \in C[e].ents : y[1] = e /\ y[3] < C[NoHistOf(x)].n}
NewReads == Settled => \A x \in Final \ Full : ({NoHistOf(x)} \cup Desc(NoHistOf(x))) \ Lowered(x) \subseteq Fresh(x)
\* probe: NewReads without the hostile exception (fails: the accepted lockout)
NewReadsAll == Settled => \A x \in Final \ Full : {NoHistOf(x)} \cup Desc(NoHistOf(x)) \subseteq Fresh(x)
\* settled: every holder holds every current epoch, established, and all alike, but epochs hostile
\* parties made (a hostile rotation commit wrapped where a holder cannot open it leaves its epoch
\* unestablished there: a lockout any writer may cause, notes/keys.md Lockouts)
Unlocked == Settled => \A v \in Final : Cur(v) # {} /\ Cur(v) \subseteq Sec(v)
HostileEpochs == {e \in EIds : C[e].by \in Hostile \cup Accomp}
Alike == Settled => \A v, w \in Final : Cur(v) \ HostileEpochs = Cur(w) \ HostileEpochs
\* settled: every honest holder holds every role commit by an honest author valid at it: the roster
\* and the names it judges by (a grant made beside a grant without history included); a
\* hostile author's may be wrapped where nobody opens it
Roster == Settled => \A v \in Final : \A i \in Ids : (C[i].rm # "" \/ C[i].gr # "") /\ C[i].by \notin Hostile \cup Accomp /\ Valid(v, i) => i \in held[v]
\* settled: a re-added m's new node opens every epoch its removal's rotator held
ReaddFresh == Settled /\ RemoveM /\ NoHistGranted(M) => Anc(RmC) \subseteq Fresh(M)
\* vacuity probe (must fail): no settled state follows every step the bounds allow
NoFullRun == ~(/\ Settled /\ nrot = MaxRot /\ nmerge = MaxMerge /\ nhostile = MaxHostile /\ nhostilef = MaxHostileF
               /\ \A x \in NoHistTo \cup HistTo : Granted(x) /\ (RemoveM => HasRm))
===============================================================================
