------------------------------ MODULE Steps ------------------------------
(* Steps under the tid (spec/sync-store.md §2). Steps are unsigned records  *)
(* [prev, epoch] whose only authority is the write recording them in        *)
(* sync.0. Every holder of thing X (admins, readers, stores: sync-only      *)
(* holders keeping content unread) holds X's role entries and judges each  *)
(* write by its author's authority (a simplified walk, below). A step is    *)
(* counted when its recording write is valid here and its prev is counted. *)
(* Head = deepest counted step, ties by lowest step ID (here: write index). *)
(* An admin issues a step when due: the head bears an epoch not current at  *)
(* it (or there is no head and it holds an epoch: a promotion), as a child  *)
(* of its head (a root if it counts none), bearing its lowest current epoch. *)
(* Epochs: created by rotation writes ("rot", or a removal "rm"/"cr"); a    *)
(* rotation supersedes every epoch its writer counted; current = counted,  *)
(* superseded by no counted epoch. A junk step bears epoch -1 (no secret).  *)
(* Walk, simplified: an admin's write is valid; r is an admin acting for an *)
(* admin account; a1 removes r (rm, a part on that account, outside X's own *)
(* admin parts) with frontier = r's writes a1 holds: r's writes outside it  *)
(* are invalid where rm applies. With Counter, r writes a backdated counter-*)
(* removal of a1 (cr); sides by Held first: whichever of rm/cr arrived first. *)
(* h is a non-admin holder (sync holder or reader: no role-writing authority) *)
(* forging step writes. h and r hold every write at once and their writes *)
(* depend only on the step and epoch they name (worst case); r's counter-  *)
(* removal keeps none of a1's writes. Delivery is causal gossip between any nodes; a role *)
(* commit is taken on its own signature, so stores move stores.            *)
(* Controls (each must fail): Subset (stores judge without the rm part),    *)
(* NoRoster (stores count any recorded step), Mono (store head never moves  *)
(* back), Stamp (stores take role commits only from nodes that can stamp),  *)
(* Link (grantee's credential is a step carried in the link), HeadRule "ts" *)
(* (trees ranked by root ts, skewed clocks).                               *)
EXTENDS Integers, FiniteSets, Sequences

CONSTANTS Adm, Stores, Readers, UseR, UseH, Counter, Grantee, Offline,
          MaxRot, MaxR, MaxH, MaxJunk, MaxComp, MaxSteps, Budget,
          HeadRule, Subset, NoRoster, Mono, Stamp, Link

VARIABLES W, held, first, ever, nrot, nr, nh, njunk, ncomp, ndue, on,
          comp, gcred, opened
vars == <<W, held, first, ever, nrot, nr, nh, njunk, ncomp, ndue, on,
          comp, gcred, opened>>

R == "r"
H == "h"
Nodes == Adm \cup Stores \cup Readers \cup (IF UseR THEN {R} ELSE {})
         \cup (IF UseH THEN {H} ELSE {})
Honest == Adm \cup Stores \cup Readers
EpochKinds == {"rot", "rm", "cr"}

Idx(Wv, k) == IF \E i \in 1..Len(Wv) : Wv[i].k = k
              THEN CHOOSE i \in 1..Len(Wv) : Wv[i].k = k ELSE 0

\* ---- judging, over an explicit view (writes Wv, held set Hs, first F) ----
RmApp(Wv, Hs, F, n) ==
  LET rm == Idx(Wv, "rm") cr == Idx(Wv, "cr") IN
  /\ rm # 0 /\ rm \in Hs
  /\ ~(cr # 0 /\ cr \in Hs /\ F = "cr")
  /\ ~(Subset /\ n \in Stores)
CrApp(Wv, Hs, F, n) ==
  LET rm == Idx(Wv, "rm") cr == Idx(Wv, "cr") IN
  /\ cr # 0 /\ cr \in Hs
  /\ ~(rm # 0 /\ rm \in Hs /\ F = "rm")

Valid(Wv, Hs, F, n, i) ==
  LET w == Wv[i] IN
  IF w.by \in Adm
  THEN ~(w.by = "a1" /\ CrApp(Wv, Hs, F, n) /\ i \notin Wv[Idx(Wv, "cr")].front)
  ELSE IF w.by = R
  THEN ~(RmApp(Wv, Hs, F, n) /\ i \notin Wv[Idx(Wv, "rm")].front)
  ELSE FALSE

RECURSIVE Cnt(_, _, _, _, _)
Cnt(Wv, Hs, F, n, i) ==
  /\ i \in Hs /\ Wv[i].k = "step"
  /\ IF NoRoster /\ n \in Stores THEN TRUE ELSE Valid(Wv, Hs, F, n, i)
  /\ (Wv[i].prev = 0 \/ Cnt(Wv, Hs, F, n, Wv[i].prev))

RECURSIVE Dp(_, _)
Dp(Wv, i) == IF Wv[i].prev = 0 THEN 1 ELSE 1 + Dp(Wv, Wv[i].prev)
RECURSIVE Rt(_, _)
Rt(Wv, i) == IF Wv[i].prev = 0 THEN i ELSE Rt(Wv, Wv[i].prev)

CSet(Wv, Hs, F, n) == {i \in Hs : Cnt(Wv, Hs, F, n, i)}
BetterD(Wv, i, j) == Dp(Wv, i) > Dp(Wv, j) \/ (Dp(Wv, i) = Dp(Wv, j) /\ i <= j)
BetterT(Wv, i, j) ==
  LET ti == Wv[Rt(Wv, i)].ts tj == Wv[Rt(Wv, j)].ts IN
  ti > tj \/ (ti = tj /\ BetterD(Wv, i, j))
Best(Wv, C, rule) ==
  IF C = {} THEN 0
  ELSE CHOOSE i \in C : \A j \in C :
         IF rule = "ts" THEN BetterT(Wv, i, j) ELSE BetterD(Wv, i, j)

Hd(n) == Best(W, CSet(W, held[n], first[n], n), HeadRule)
\* what a store answers and judges stamps by (Mono: the deepest ever counted)
SHead(n) == IF Mono /\ n \in Stores THEN Best(W, ever[n], "depth") ELSE Hd(n)

RawEpochs(n) == {i \in held[n] : W[i].k \in EpochKinds}
Epochs(n) == {i \in RawEpochs(n) : Valid(W, held[n], first[n], n, i)}
Current(n) == {e \in Epochs(n) : \A e2 \in Epochs(n) : e \notin W[e2].anc}
AdminAt(n) == n \in Adm /\ on[n] /\ ~(n = "a1" /\ CrApp(W, held[n], first[n], n))
Due(n) ==
  /\ AdminAt(n) /\ Current(n) # {}
  /\ IF Hd(n) = 0 THEN TRUE ELSE W[Hd(n)].ep \notin Current(n)
Min(S) == CHOOSE x \in S : \A y \in S : x <= y

\* ---- actions ----
Rec(k, by, prev, ep, anc, front, ts) ==
  [k |-> k, by |-> by, prev |-> prev, ep |-> ep, anc |-> anc,
   front |-> front, ts |-> ts, deps |-> held[by]]
Add(n, r) ==
  /\ W' = Append(W, r)
  /\ held' = [x \in Nodes |->
                IF x \in {n, H, R} THEN held[x] \cup {Len(W) + 1} ELSE held[x]]
  /\ first' = IF r.k \in {"rm", "cr"} /\ first[n] = "none"
              THEN [first EXCEPT ![n] = r.k] ELSE first

Cnts == <<nrot, nr, nh, njunk, ncomp, ndue>>
G == <<on, comp, gcred, opened>>

Rot(n) ==
  /\ AdminAt(n) /\ nrot < MaxRot
  /\ Add(n, Rec("rot", n, 0, 0, Epochs(n), {}, 0))
  /\ nrot' = nrot + 1
  /\ UNCHANGED <<nr, nh, njunk, ncomp, ndue>> /\ UNCHANGED G

Issue(n) ==
  /\ Due(n) /\ ndue < MaxSteps
  /\ \E t \in (IF HeadRule = "ts" /\ Hd(n) = 0 THEN 1..2 ELSE {0}) :
       Add(n, Rec("step", n, Hd(n), Min(Current(n)), {}, {}, t))
  /\ ndue' = ndue + 1
  /\ UNCHANGED <<nrot, nr, nh, njunk, ncomp>> /\ UNCHANGED G

Junk(n) ==
  /\ AdminAt(n) /\ njunk < MaxJunk /\ Hd(n) # 0
  /\ Add(n, Rec("step", n, Hd(n), -1, {}, {}, 0))
  /\ njunk' = njunk + 1
  /\ UNCHANGED <<nrot, nr, nh, ncomp, ndue>> /\ UNCHANGED G

Remove ==
  /\ UseR /\ AdminAt("a1") /\ Idx(W, "rm") = 0
  /\ Add("a1", Rec("rm", "a1", 0, 0, Epochs("a1"),
                   {i \in held["a1"] : W[i].by = R}, 0))
  /\ UNCHANGED Cnts /\ UNCHANGED G

CounterRm ==
  /\ Counter /\ UseR /\ Idx(W, "cr") = 0
  /\ Add(R, [Rec("cr", R, 0, 0, RawEpochs(R), {}, 0) EXCEPT !.deps = {}])
  /\ UNCHANGED Cnts /\ UNCHANGED G

RStep ==
  /\ UseR /\ nr < MaxR
  /\ \E p \in {0} \cup {i \in held[R] : W[i].k = "step"},
        e \in RawEpochs(R) \cup {-1} :
       \E t \in (IF HeadRule = "ts" /\ p = 0 THEN 1..2 ELSE {0}) :
         Add(R, [Rec("step", R, p, e, {}, {}, t) EXCEPT !.deps = {p, e} \ {0, -1}])
  /\ nr' = nr + 1
  /\ UNCHANGED <<nrot, nh, njunk, ncomp, ndue>> /\ UNCHANGED G

RRot ==
  /\ UseR /\ nr < MaxR
  /\ Add(R, [Rec("rot", R, 0, 0, RawEpochs(R), {}, 0) EXCEPT !.deps = {}])
  /\ nr' = nr + 1
  /\ UNCHANGED <<nrot, nh, njunk, ncomp, ndue>> /\ UNCHANGED G

HForge ==
  /\ UseH /\ nh < MaxH
  /\ \E p \in {0} \cup {i \in held[H] : W[i].k = "step"},
        e \in RawEpochs(H) \cup {-1} :
       \E t \in (IF HeadRule = "ts" /\ p = 0 THEN 1..2 ELSE {0}) :
         Add(H, [Rec("step", H, p, e, {}, {}, t) EXCEPT !.deps = {p, e} \ {0, -1}])
  /\ nh' = nh + 1
  /\ UNCHANGED <<nrot, nr, njunk, ncomp, ndue>> /\ UNCHANGED G

\* causal gossip; Stamp: a store takes no role commit from a store
Deliver(m, n) ==
  /\ n \notin {H, R}
  /\ m \in Adm => on[m]
  /\ ~(Stamp /\ m \in Stores /\ n \in Stores)
  /\ \E i \in held[m] \ held[n] :
       /\ W[i].deps \subseteq held[n]
       /\ held' = [held EXCEPT ![n] = @ \cup {i}]
       /\ first' = IF W[i].k \in {"rm", "cr"} /\ first[n] = "none"
                   THEN [first EXCEPT ![n] = W[i].k] ELSE first
  /\ UNCHANGED W /\ UNCHANGED Cnts /\ UNCHANGED G

GoOff(n) ==
  /\ Offline /\ n \in Adm /\ on[n]
  /\ on' = [on EXCEPT ![n] = FALSE]
  /\ UNCHANGED <<W, held, first, comp, gcred, opened>> /\ UNCHANGED Cnts

\* a grant to g, a holder granted without history
Grant ==
  /\ Grantee /\ Idx(W, "grant") = 0 /\ AdminAt("a1")
  /\ Hd("a1") # 0
  /\ Add("a1", Rec("grant", "a1", 0, 0, {}, {}, 0))
  /\ gcred' = IF Link THEN Hd("a1") ELSE 0
  /\ UNCHANGED Cnts /\ UNCHANGED <<on, comp, opened>>

\* g proves itself to a store that judges it a holder, and gets Head
Ask(s) ==
  /\ Grantee /\ ~Link /\ ~opened
  /\ LET gi == Idx(W, "grant") IN
       gi # 0 /\ gi \in held[s] /\ Valid(W, held[s], first[s], s, gi)
  /\ SHead(s) # gcred
  /\ gcred' = SHead(s)
  /\ UNCHANGED <<W, held, first, on, comp, opened>> /\ UNCHANGED Cnts

\* g opens by its claim at a counted, uncompacted step
Open(s) ==
  /\ Grantee /\ ~opened /\ gcred # 0
  /\ Cnt(W, held[s], first[s], s, gcred) /\ gcred \notin comp
  /\ opened' = TRUE
  /\ UNCHANGED <<W, held, first, on, comp, gcred>> /\ UNCHANGED Cnts

RECURSIVE Anc(_, _)
Anc(Wv, i) == IF Wv[i].prev = 0 THEN {} ELSE {Wv[i].prev} \cup Anc(Wv, Wv[i].prev)

\* a role compaction: claims at steps behind the compactor's head go
Compact(n) ==
  /\ Grantee /\ AdminAt(n) /\ ncomp < MaxComp /\ Hd(n) # 0
  /\ Anc(W, Hd(n)) \ comp # {}
  /\ comp' = comp \cup Anc(W, Hd(n))
  /\ ncomp' = ncomp + 1
  /\ UNCHANGED <<W, held, first, on, gcred, opened>>
  /\ UNCHANGED <<nrot, nr, nh, njunk, ndue>>

EverUpd ==
  ever' = IF Mono
          THEN [n \in Nodes |-> ever[n] \cup CSet(W', held'[n], first'[n], n)]
          ELSE ever
S(A) == A /\ EverUpd

Init ==
  /\ W = <<>> /\ held = [n \in Nodes |-> {}] /\ first = [n \in Nodes |-> "none"]
  /\ ever = [n \in Nodes |-> {}]
  /\ nrot = 0 /\ nr = 0 /\ nh = 0 /\ njunk = 0 /\ ncomp = 0 /\ ndue = 0
  /\ on = [n \in Adm |-> TRUE] /\ comp = {} /\ gcred = 0 /\ opened = FALSE

Next ==
  \/ \E n \in Adm : S(Rot(n)) \/ S(Issue(n)) \/ S(Junk(n)) \/ S(GoOff(n))
                    \/ S(Compact(n))
  \/ \E s \in Stores : S(Ask(s)) \/ S(Open(s))
  \/ S(Remove) \/ S(CounterRm) \/ S(RStep) \/ S(RRot) \/ S(HForge) \/ S(Grant)
  \/ \E m \in Nodes, n \in Nodes : m # n /\ S(Deliver(m, n))

Fair ==
  /\ \A m \in Honest, n \in Honest : m # n => WF_vars(S(Deliver(m, n)))
  /\ \A n \in Adm : WF_vars(S(Issue(n)))
  /\ \A s \in Stores : WF_vars(S(Ask(s))) /\ WF_vars(S(Open(s)))

Spec == Init /\ [][Next]_vars /\ Fair

\* ---- properties ----
\* the same held commits and side give the same head
HeadFn == \A n, m \in Honest :
            held[n] = held[m] /\ first[n] = first[m] => SHead(n) = SHead(m)

\* no store or reader on a1's side (or no side) has a head whose path holds a
\* step recorded by h, or by r outside the frontier of a removal it holds
Legit(s, i) ==
  \/ W[i].by \in Adm
  \/ /\ W[i].by = R
     /\ \/ Idx(W, "rm") = 0 \/ Idx(W, "rm") \notin held[s]
        \/ i \in W[Idx(W, "rm")].front
RECURSIVE PathLegit(_, _)
PathLegit(s, i) == Legit(s, i) /\ (W[i].prev = 0 \/ PathLegit(s, W[i].prev))
NoCapture == \A s \in Stores \cup Readers :
               first[s] # "cr" => (SHead(s) = 0 \/ PathLegit(s, SHead(s)))

NoStorm == ndue <= Budget

\* the head depends on held commits alone, not on clocks
ClockFree == \A n \in Honest :
               Hd(n) = Best(W, CSet(W, held[n], first[n], n), "depth")

Converge == <>[](\A n, m \in Honest : first[n] = first[m] => SHead(n) = SHead(m))
Settles == <>[](\A n \in Adm : ~Due(n))
StoresConverge == <>[](\A s, t \in Stores : SHead(s) = SHead(t))
Opened == Idx(W, "grant") # 0 ~> opened
=============================================================================
