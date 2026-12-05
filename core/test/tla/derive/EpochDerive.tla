---- MODULE EpochDerive ----
\* Epoch-level derivation (notes/epoch-derivation.md): every epoch of a role
\* of D is DERIVED (secret = kdf(mint admin M's epoch secret, tid, salt)) or
\* RANDOM (boxed). No dependent/independent state, no promotion. One role
\* (read): content is what leaks.
\*
\* Parties: m1, m2 admins of M (so admins of D through the record grant);
\* y a reader of M (reader of D through it) that m1 or m2 may remove from M;
\* h a direct admin of D (not of M); x a direct reader of D that h, m1 or m2
\* may remove (or that leaves by itself, carrying no rotation).
\* h may lower M's record grant (M's holders leave D).
\*
\* Crypto as access, conservatively: a party holds every secret boxed to it
\* ever, every derived secret of every salt from every M epoch it holds
\* (salts are public), every random epoch boxed to M at an M epoch it holds,
\* and the history a held epoch's lineage carries. Nodes know commits in any
\* order, a commit only once the departures it names are known (Met).
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS MaxM, MaxD, MaxW,
  IntCounter,       \* control: a derived bump's salt is (max known + 1), not fresh
  NoBump,           \* control: a derived epoch covers a departure from D with no bump
  DeriveAfterLower, \* control: derived epochs still count once the record grant is lowered
  NoMCover,         \* control: a derived epoch ignores its M epoch's coverage
  KeyedM,           \* M carries a KEM key a non-holder of M seals to
  DeriveOnly,       \* control: no random rotations
  SelfLeave,        \* x may leave by itself (no rotation)
  Lowering          \* h may lower M's record grant

NONE == 999  \* no M box
Writers == {"m1", "m2", "h"}
MAdmins == {"m1", "m2"}
Parties == {"m1", "m2", "h", "x", "y"}

VARIABLES commits, boxes, hbox, know, writes, nid
vars == <<commits, boxes, hbox, know, writes, nid>>

\* One commit shape. type "M": an M rotation (dep "y": removing y, in one
\* commit). type "D": a D lineage, kind "salt" (derived) or "rand"; dep "x"
\* (removing x), "rec" (lowering the record grant) or "none". type "SX": x's
\* self-removal. names: departures the rotator knew (what it covers).
Rec(id, type, kind, ctr, names, dep, boxed, mbox, lists, hist, by, rs) ==
  [id |-> id, type |-> type, kind |-> kind, ctr |-> ctr, names |-> names,
   dep |-> dep, boxed |-> boxed, mbox |-> mbox, lists |-> lists,
   hist |-> hist, by |-> by, rs |-> rs]

Init ==
  /\ commits = { Rec(0, "M", "-", 0, {}, "none", {"m1", "m2", "y"}, NONE, {}, {}, "-", TRUE),
                 Rec(1, "D", "salt", 0, {}, "none", {}, NONE, {}, {}, "-", TRUE) }
  /\ boxes = { <<"x", <<"d", 0, 0>>>>, <<"h", <<"d", 0, 0>>>> }
  /\ hbox = {}
  /\ know = [n \in Writers |-> {0, 1}]
  /\ writes = {}
  /\ nid = 2

MCom == {c \in commits : c.type = "M"}
DCom == {c \in commits : c.type = "D"}
MById(i) == CHOOSE c \in MCom : c.id = i
DById(i) == CHOOSE c \in DCom : c.id = i
AllCtrs == {c.ctr : c \in {d \in DCom : d.kind = "salt"}}
Max(S) == CHOOSE v \in S : \A w \in S : v >= w

\* ---- what a party can open (global, every box ever) ----
RECURSIVE MClose(_, _)
MClose(S, k) == IF k = 0 THEN S ELSE MClose(S \cup UNION {MById(i).hist : i \in S}, k - 1)
MHeld(p) == MClose({c.id : c \in {c2 \in MCom : p \in c2.boxed}}, MaxM)

LinOf(s) == IF s[1] = "r" THEN {d \in DCom : d.id = s[2]}
            ELSE {d \in DCom : d.kind = "salt" /\ d.ctr = s[2]}
DBase(p) ==
  {b[2] : b \in {bb \in boxes : bb[1] = p}}
  \cup {<<"d", c, i>> : c \in AllCtrs, i \in MHeld(p)}
  \cup {<<"r", d.id>> : d \in {dd \in DCom : dd.kind = "rand" /\ dd.mbox \in MHeld(p)}}
RECURSIVE DClose(_, _)
\* A history box is keyed by one epoch (one M epoch's derived epoch, not the salt's).
DClose(S, k) == IF k = 0 THEN S
                ELSE DClose(S \cup UNION {hb[2] : hb \in {e \in hbox : e[1] \in S}}, k - 1)
Held(p) == DClose(DBase(p), MaxD)

\* ---- a writer's view ----
KnownC(n) == {c \in commits : c.id \in know[n]}
KM(n) == {c \in KnownC(n) : c.type = "M"}
CurM(n) == {c \in KM(n) : ~\E c2 \in KM(n) : c.id \in c2.lists}
YGone(n) == \E c \in KM(n) : c.dep = "y"
XGone(n) == \E c \in KnownC(n) : c.dep = "x"
RecGone(n) == \E c \in KnownC(n) : c.dep = "rec"
DDeps(n) == (IF XGone(n) THEN {"x"} ELSE {}) \cup (IF YGone(n) THEN {"y"} ELSE {})
            \cup (IF RecGone(n) THEN {"rec"} ELSE {})
MCovers(m, n) == ~YGone(n) \/ "y" \in m.names
KDL(n) == {c \in KnownC(n) : c.type = "D"}
CurD(n) == {c \in KDL(n) : ~\E c2 \in KDL(n) : c.id \in c2.lists}
Entitled(n) == n = "h" \/ ~RecGone(n)
DirectCur(n, dep) == {"h"} \cup (IF XGone(n) \/ dep = "x" THEN {} ELSE {"x"})

Conc(L, n) == IF L.kind = "salt" THEN {<<"d", L.ctr, m.id>> : m \in CurM(n)}
              ELSE {<<"r", L.id>>}
\* Does secret s of lineage L cover every departure n knows?
Covers(L, s, n) ==
  /\ "x" \in DDeps(n) => ("x" \in L.names \/ (NoBump /\ L.kind = "salt"))
  /\ "y" \in DDeps(n) => IF L.kind = "salt" THEN ("y" \in MById(s[3]).names \/ NoMCover)
                         ELSE (L.mbox = NONE \/ "y" \in MById(L.mbox).names)
  /\ "rec" \in DDeps(n) => IF L.kind = "salt" THEN DeriveAfterLower ELSE "rec" \in L.names
Usable(n) == {s \in UNION {Conc(L, n) : L \in CurD(n)} :
                \E L \in CurD(n) : s \in Conc(L, n) /\ Covers(L, s, n) /\ s \in Held(n)}
\* History a new lineage carries: the D secrets n holds of lineages and M epochs it knows.
Known(s, n) == IF s[1] = "r" THEN s[2] \in know[n]
               ELSE (\E L \in KDL(n) : L.kind = "salt" /\ L.ctr = s[2]) /\ s[3] \in know[n]
HistOf(n) == {s \in Held(n) : Known(s, n)}
GoneParties(D) == (IF "x" \in D THEN {"x"} ELSE {}) \cup (IF "y" \in D THEN {"y"} ELSE {})
                  \cup (IF "rec" \in D THEN {"m1", "m2", "y"} ELSE {})

\* ---- rotation rules ----
\* Derived: the rotator holds a current M epoch covering what it knows of M,
\* and M's holders are entitled (the record grant stands in its view).
DerivedOK(n, m) == /\ n \in MAdmins /\ m \in CurM(n) /\ (MCovers(m, n) \/ NoMCover)
                   /\ m.id \in MHeld(n) /\ (~RecGone(n) \/ DeriveAfterLower)
\* Random seals M at a current covering M epoch: symmetric when the rotator
\* holds it, else to its KEM key (KeyedM).
MSeal(n) == {m \in CurM(n) : MCovers(m, n) /\ (m.id \in MHeld(n) \/ KeyedM)}
CanRotate(n) == ~DeriveOnly \/ \E m \in CurM(n) : DerivedOK(n, m)

DepOK(n, dep) ==
  CASE dep = "none" -> TRUE
    [] dep = "x"    -> ~XGone(n)
    [] dep = "rec"  -> n = "h" /\ Lowering /\ ~RecGone(n)

DSalt(n, dep) ==
  /\ dep # "rec"
  /\ \E m \in CurM(n) : DerivedOK(n, m) /\
       LET ctr == IF IntCounter THEN 1 + Max({L.ctr : L \in {d \in KDL(n) : d.kind = "salt"}}) ELSE nid
           L == Rec(nid, "D", "salt", ctr, DDeps(n) \cup (IF dep = "x" THEN {"x"} ELSE {}),
                    dep, {}, NONE, {c.id : c \in CurD(n)}, HistOf(n), n, ~RecGone(n))
       IN /\ commits' = commits \cup {L}
          /\ boxes' = boxes \cup {<<p, <<"d", ctr, m.id>>>> : p \in DirectCur(n, dep)}
          /\ hbox' = hbox \cup {<<<<"d", ctr, m.id>>, HistOf(n)>>}

DRand(n, dep) ==
  /\ ~DeriveOnly
  /\ LET rs == ~RecGone(n) /\ dep # "rec"
         names == DDeps(n) \cup (IF dep = "none" THEN {} ELSE {dep})
         mk(mb) == Rec(nid, "D", "rand", 0, names, dep, {}, mb, {c.id : c \in CurD(n)}, HistOf(n), n, rs)
     IN /\ IF rs /\ MSeal(n) # {}
           THEN \E m \in MSeal(n) : commits' = commits \cup {mk(m.id)}
           ELSE commits' = commits \cup {mk(NONE)}
        /\ boxes' = boxes \cup {<<p, <<"r", nid>>>> : p \in DirectCur(n, dep)}
        /\ hbox' = hbox \cup {<<<<"r", nid>>, HistOf(n)>>}

DRot(n) ==
  /\ n \in Writers /\ Entitled(n) /\ Cardinality(DCom) < MaxD
  /\ \E dep \in {"none", "x", "rec"} :
       /\ DepOK(n, dep)
       /\ (dep = "x" => n \in {"h", "m1", "m2"})
       /\ (DSalt(n, dep) \/ DRand(n, dep))
  /\ know' = [know EXCEPT ![n] = @ \cup {nid}]
  /\ nid' = nid + 1
  /\ UNCHANGED writes

MRot(n) ==
  /\ n \in MAdmins /\ Cardinality(MCom) < MaxM
  /\ \E dep \in {"none", "y"} :
       /\ dep = "y" => ~YGone(n)
       /\ LET gone == YGone(n) \/ dep = "y"
              c == Rec(nid, "M", "-", 0, IF gone THEN {"y"} ELSE {}, dep,
                       IF gone THEN {"m1", "m2"} ELSE {"m1", "m2", "y"}, NONE,
                       {m.id : m \in CurM(n)}, {i \in MHeld(n) : i \in know[n]}, n, TRUE)
          IN commits' = commits \cup {c}
  /\ know' = [know EXCEPT ![n] = @ \cup {nid}]
  /\ nid' = nid + 1
  /\ UNCHANGED <<boxes, hbox, writes>>

SelfX ==
  /\ SelfLeave /\ ~\E c \in commits : c.type = "SX"
  /\ ~\E c \in commits : c.dep = "x"
  /\ commits' = commits \cup {Rec(nid, "SX", "-", 0, {}, "x", {}, NONE, {}, {}, "x", TRUE)}
  /\ nid' = nid + 1
  /\ UNCHANGED <<boxes, hbox, know, writes>>

\* Re-box a direct holder at a current epoch the node holds (re-seal). Made
\* by M's admins only (the boxes a rotation of M owes; h's own rotations box
\* every current holder already), to bound the search.
Rebox(n) ==
  /\ n \in MAdmins /\ Entitled(n)
  /\ \E p \in DirectCur(n, "none"), L \in CurD(n) :
       \E s \in Conc(L, n) : /\ s \in Held(n) /\ <<p, s>> \notin boxes
                             /\ boxes' = boxes \cup {<<p, s>>}
                             \* new history only at an epoch not blocked (spec/crypto.md §4 History box)
                             /\ hbox' = IF Covers(L, s, n) THEN hbox \cup {<<s, HistOf(n)>>} ELSE hbox
  /\ UNCHANGED <<commits, know, writes, nid>>

\* Met: a commit is known only with the departures it names.
DepKnownWith(n, c, k) ==
  \/ c.dep = k
  \/ \E c2 \in KnownC(n) : c2.dep = k
Deliver(n) ==
  /\ n \in Writers
  /\ \E c \in commits :
       /\ c.id \notin know[n]
       /\ \A k \in c.names : DepKnownWith(n, c, k)
       /\ know' = [know EXCEPT ![n] = @ \cup {c.id}]
  /\ UNCHANGED <<commits, boxes, hbox, writes, nid>>

Write(n) ==
  /\ n \in Writers /\ Entitled(n) /\ Cardinality(writes) < MaxW
  /\ \E s \in Usable(n) :
       writes' = writes \cup {[w |-> n, ep |-> s, gone |-> GoneParties(DDeps(n))]}
  /\ UNCHANGED <<commits, boxes, hbox, know, nid>>

Next == \E n \in Writers : DRot(n) \/ MRot(n) \/ Rebox(n) \/ Deliver(n) \/ Write(n)
        \/ SelfX

Spec == Init /\ [][Next]_vars

\* ---- properties ----
\* Safety: content written knowing a party's departure (from D, from M, or
\* M's from D) is never opened by that party.
NoLeak == \A wr \in writes : \A p \in wr.gone : wr.ep \notin Held(p)
\* No designated node: an entitled writer either has an epoch to write under
\* or may itself make a rotation giving one.
NoStuck == \A n \in Writers : Entitled(n) => (Usable(n) # {} \/ CanRotate(n))
\* M's holders reached: a random epoch made while the record grant stands
\* (in its rotator's view) boxes M.
ReachM == \A c \in DCom : (c.kind = "rand" /\ c.rs) => c.mbox # NONE
\* Probes (each must fail: the case is reachable, so the invariants above are
\* not passing vacuously).
ProbeKnowingDerived == ~\E wr \in writes : wr.gone # {} /\ wr.ep[1] = "d" /\ wr.ep[2] # 0
ProbeKnowingRandom == ~\E wr \in writes : wr.gone # {} /\ wr.ep[1] = "r"
ProbeMovedWithM == ~\E wr \in writes : "y" \in wr.gone /\ wr.ep[1] = "d" /\ wr.ep[3] # 0 /\ wr.w = "h"
====
