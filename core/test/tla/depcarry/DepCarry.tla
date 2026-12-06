---- MODULE DepCarry ----
\* Carriage together with keys under the dependence proposal
\* (notes/dependence-proposal.md, notes/carriage-design.md): opens per sharing
\* point whose credentials are the point's epochs (derived or random), moving
\* at each rotation of the mint admin and at salt and random rotations; claim
\* keys of direct holders, a group's sync-level claim key among them; ended
\* opens served up to the superseding entry; a per-peer cursor (the change
\* log) with listing after a dropped record.
\*
\* Thing D minted with M (key-minted). Sharing points: M, and D (it has direct
\* grants from the start). An open of M covers M and D (record grant); an open
\* of D covers D. Parties, one node each:
\*   m  admin of M (M's only rotator), so admin and writer of D; admin of group R
\*   y  reader of M, so of D through it; m may remove y from M
\*   x  direct reader of D; m may remove it; it may make a random rotation of D
\*      (as a direct writer would, sealed to M by M's KEM key); it may spoof: box
\*      D's holders at a derived epoch naming an epoch of M that does not exist
\*   g  holds group R at sync only; R holds read on D, so g keeps D unread;
\*      m may remove g from R (R rotates)
\*   h  m may grant it read on D (told out of band)
\* Units: "M" (M's rotations), "D" (D's role commits and content), "R".
\* Delivery only by carriage: Sync(a, b, P) moves what a serves b under its
\* judgement of b's credentials of point P, in a's log order.
EXTENDS Naturals, FiniteSets, Sequences, TLC

CONSTANTS MaxW, MaxDrop,
  Acts,       \* subset of {"remy","remx","remg","granth","xrot","spoof"}
  Links,      \* pairs of nodes that connect (both ways)
  \* rules (TRUE in the design) and controls
  ReboxHead,  \* a box of D at a derived epoch states M's epoch it derives from: D's
              \* holders move D's head by it
  NamedByM,   \* a box names an epoch of M only where its writer holds M (a commit naming
              \* one by any other writer is invalid)
  ReboxFirst, \* a node takes a write at a derived epoch only once it holds a box of D
              \* at that epoch (a re-box, grant or rotation) or M's epoch itself; the
              \* writer logs one first
  PubKey,     \* M's public key record reaches D's holders: M's rotations, in no order
  Claims,     \* claim keys of direct holders open whole at a head claim
  SyncClaim,  \* a holder's sync secret gives its claim key (g opens by R's)
  Hist,       \* a grant boxes the past epochs too (derived ones included)
  SyncDue,    \* a departure through a holder at sync makes D's rotation due before a write
  CursorUntil,\* an ended open's cursor stops at its until (else at the log's end)
  Listing,    \* a dropped record lists from the start (else resumes at the log's end)
  CredLog,    \* a credential change re-judges an open (else judged once per record)
  PointsD,    \* D opens as a sharing point (else only key-minted M)
  OpenCover,  \* a credential opens whole only while its epoch covers every departure
              \* the judging node knows (as a store takes stamps); else ended there
  HeadByKeys, \* a node holding no epoch of M moves D's derived head by M's keysets it
              \* holds (C_pubkey's question), not only by boxes naming an epoch of M
  \* the outside rules (notes/epoch-derivation.md; FALSE, FALSE, FALSE: today's spec)
  Share,      \* no re-box at a derived epoch: a derived epoch reaches a node outside M
              \* only as published by a box naming it, current there until a rotation of
              \* D supersedes it, never moved by M; m's rotations of D are random while
              \* D has a holder outside M (here always: R)
  StaleByKeys,\* a node outside M judges a published derived epoch as a box to M at its
              \* epoch of M: blocked once it holds M's keyset above it (else, today's spec,
              \* a departure from M is none of D's and the epoch stays current there)
  Blocks,     \* a derived epoch some holder outside M has no box at is blocked at m: m
              \* rotates random before writing (with Share; no re-box replaces it)
  StepOwn     \* every sync epoch's step secret from D's own secrets (a derived one's
              \* claim epoch published with it): a reader outside M writes real claims at a
              \* derived epoch too (else only a holder of M can)

NONE == 0
\* the epoch of M a spoof names (epochs of M are ids of M's rotations): no
\* commit's id, above any M rotates to
FAKE == 99
UNSET == [k |-> "unset", u |-> 0]
Nodes == {"m", "y", "x", "g", "h"}
Points == {"M", "D"}
Cov(P) == IF P = "M" THEN {"M", "D"} ELSE {"D"}

VARIABLES cs, log, cur, st, drops
vars == <<cs, log, cur, st, drops>>

\* a commit: kind "mrot" | "rrot" | "dgen" | "drot" | "rebox" | "grant" | "write"
Com(unit, kind, by, names, boxed, sboxed, boxes, lin, mk, lists, ep, gone) ==
  [unit |-> unit, kind |-> kind, by |-> by, names |-> names, boxed |-> boxed,
   sboxed |-> sboxed, boxes |-> boxes, lin |-> lin, mk |-> mk, lists |-> lists,
   ep |-> ep, gone |-> gone]

\* ids: 1 M_0 (m, y), 2 R_0 (m reads, g at sync), 3 D's genesis: salt lineage 3
\* at M_1, direct holders x and R (at R_2); x and g hold M_1 (public key record)
Init ==
  /\ cs = << Com("M", "mrot", "m", {}, {"m", "y"}, {}, {}, "-", NONE, {}, NONE, {}),
            Com("R", "rrot", "m", {}, {"m"}, {"g"}, {}, "-", NONE, {}, NONE, {}),
            Com("D", "dgen", "m", {}, {}, {}, {<<<<"N", "x">>, <<"d", 3, 1>>>>, <<<<"R", 2>>, <<"d", 3, 1>>>>},
                "salt", NONE, {}, NONE, {}) >>
  /\ log = [n \in Nodes |-> CASE n = "m" -> <<1, 2, 3>>
                              [] n = "y" -> <<1, 3>>
                              [] n = "x" -> <<1, 3>>
                              [] n = "g" -> <<2, 1, 3>>
                              [] n = "h" -> <<>>]
  /\ cur = [k \in Nodes \X Nodes \X Points |-> 0]
  /\ st = [k \in Nodes \X Nodes \X Points |-> UNSET]
  /\ drops = 0

Max(S) == CHOOSE v \in S : \A w \in S : w <= v
Min(S) == CHOOSE v \in S : \A w \in S : v <= w
Kn(n) == {log[n][i] : i \in 1..Len(log[n])}
Pos(n, id) == CHOOSE i \in 1..Len(log[n]) : log[n][i] = id
Of(n, k) == {i \in Kn(n) : cs[i].kind = k}
Done(k, tok) == \E i \in 1..Len(cs) : cs[i].kind = k /\ tok \in cs[i].names
Granted == \E i \in 1..Len(cs) : cs[i].kind = "grant"

\* ---- a node's view ----
MKn(n) == Of(n, "mrot")
\* a commit of D naming an epoch of M by a writer not holding M is invalid
\* (x's grant boxes at derived epochs already named, naming none: valid)
Invalid(i) == NamedByM /\ cs[i].kind = "spoof"
DCom(n) == {i \in Kn(n) : cs[i].unit = "D" /\ ~Invalid(i)}
\* the epochs of M n knows: M's rotations it holds, and those D's boxes name
\* (D's genesis always; re-boxes, grants and rotations under ReboxHead)
Named(i) == IF Invalid(i) THEN {} ELSE {bx[2][3] : bx \in {b \in cs[i].boxes : b[2][1] = "d"}}
NamedBy(n, k) == {i \in DCom(n) : (ReboxHead \/ cs[i].kind = "dgen") /\ k \in Named(i)}
MSec(n) == {k \in MKn(n) : n \in cs[k].boxed}
\* a node holding an epoch of M moves D's derived head by M's rotations; one
\* holding none, by boxes naming an epoch of M (HeadByKeys: by M's keysets too)
MNames(n) == (IF MSec(n) # {} \/ HeadByKeys THEN MKn(n) ELSE {})
             \cup UNION {Named(i) : i \in {j \in DCom(n) : ReboxHead \/ cs[j].kind = "dgen"}}
\* the newest epoch of M n holds a keyset of, for sealing (M's public key record)
MKeyCur(n) == Max(MNames(n) \cup MKn(n) \cup {cs[i].mk : i \in {j \in DCom(n) : cs[j].lin = "rand"}})
\* where n first learnt M's epoch k
MPos(n, k) == Min({Pos(n, i) : i \in NamedBy(n, k) \cup ({k} \cap MKn(n))})
CurM(n) == Max(MNames(n))
RKn(n) == Of(n, "rrot")
RCur(n) == IF RKn(n) = {} THEN 2 ELSE Max(RKn(n))
\* R's keysets n holds: as a reader of R, or at sync
RRead(n) == {v \in RKn(n) : n \in cs[v].boxed}
RSync(n) == {v \in RKn(n) : n \in cs[v].boxed \cup cs[v].sboxed}
DL(n) == Of(n, "dgen") \cup Of(n, "drot")
CurL(n) == {L \in DL(n) : ~\E L2 \in DL(n) : L \in cs[L2].lists}
Sec(L, k) == IF cs[L].lin = "salt" THEN <<"d", L, k>> ELSE <<"r", L, NONE>>
\* Share: at a node holding no epoch of M, each published derived epoch of a
\* current salt lineage is current (M moves nothing there)
DSecs(n, L) == IF Share /\ cs[L].lin = "salt" /\ MSec(n) = {}
               THEN {<<"d", L, k>> : k \in MNames(n)} ELSE {Sec(L, CurM(n))}
CurD(n) == IF DL(n) = {} THEN {} ELSE UNION {DSecs(n, L) : L \in CurL(n)}
\* the recipient is n, or R at a keyset n holds at sync
For(n, rcp) == IF rcp[1] = "N" THEN rcp[2] = n ELSE rcp[2] \in RSync(n)
NHeld(n) ==
  UNION {{b[2] : b \in {bb \in cs[i].boxes : For(n, bb[1])}} : i \in DCom(n)}
  \cup {<<"d", L, k>> : L \in {L2 \in DL(n) : cs[L2].lin = "salt"}, k \in MSec(n)}
  \cup {<<"r", L, NONE>> : L \in {L2 \in DL(n) : cs[L2].lin = "rand" /\ cs[L2].mk \in MSec(n)}}
\* h follows D once told of its grant (the locator), holding nothing yet
Follows(n, P) == IF P = "M" THEN MSec(n) # {} ELSE DL(n) # {} \/ NHeld(n) # {} \/ (n = "h" /\ Granted)

\* epochs of M whose keysets n holds: M's rotations, and those a random rotation
\* of D carries (the keyset its box to M names, spec/crypto.md §4 Carried)
Carriers(n) == {i \in DCom(n) : cs[i].lin = "rand"}
MKnC(n) == MKn(n) \cup {cs[i].mk : i \in Carriers(n)}
\* departures known at n (tokens = parties)
Deps(n) == (IF \E i \in DL(n) : "x" \in cs[i].names THEN {"x"} ELSE {})
           \cup (IF \E k \in MKnC(n) : "y" \in cs[k].names THEN {"y"} ELSE {})
           \cup (IF \E i \in RKn(n) : "g" \in cs[i].names THEN {"g"} ELSE {})
\* y's departure from M, at a node holding no epoch of M and judging a derived
\* epoch: today's spec counts it none of D's (the epoch stays current there until
\* a greater epoch of M is named); StaleByKeys judges it as a box to M at s[3]
CoversT(n, s, t) ==
  CASE t = "x" -> "x" \in cs[s[2]].names
    [] t = "y" -> IF s[1] = "d"
                  THEN (MSec(n) = {} /\ ~StaleByKeys /\ ~HeadByKeys) \/ (s[3] \in DOMAIN cs /\ "y" \in cs[s[3]].names)
                  ELSE "y" \in cs[cs[s[2]].mk].names
    [] t = "g" -> ~SyncDue \/ "g" \in cs[s[2]].names
Covers(n, s) == \A t \in Deps(n) : CoversT(n, s, t)
\* the commits of n recording departure t
DepPos(n, t) ==
  IF t = "y" THEN {Pos(n, k) : k \in {k2 \in MKn(n) : "y" \in cs[k2].names}}
                  \cup {Pos(n, i) : i \in {j \in Carriers(n) : "y" \in cs[cs[j].mk].names}}
  ELSE {Pos(n, i) : i \in {j \in Kn(n) : t \in cs[j].names /\ cs[j].kind = (IF t = "x" THEN "drot" ELSE "rrot")}}
Usable(n) == {s \in CurD(n) \cap NHeld(n) : Covers(n, s)}
\* direct holders of D in n's view, R at its current keyset
Out(n) == (IF \E i \in Kn(n) : cs[i].kind = "grant" THEN {<<"N", "h">>} ELSE {})
          \cup (IF "x" \in Deps(n) THEN {} ELSE {<<"N", "x">>}) \cup {<<"R", RCur(n)>>}

\* ---- judging an open ----
DSecKnown(a, s) == s[2] \in DL(a) /\ (s[1] = "d" => s[3] \in MNames(a))
SupPos(a, s) ==
  Min({Pos(a, L2) : L2 \in {L3 \in DL(a) : s[2] \in cs[L3].lists}}
      \cup (IF s[1] = "d" THEN {MPos(a, k) : k \in {k2 \in MNames(a) : k2 > s[3]}} ELSE {}))
\* a head claim at a that b can make: a box at a current epoch to a holder b acts for
\* the box's commit carries a real claim for it: its writer holds the step secret
\* of a derived epoch only by M's (or, StepOwn, by D's own secrets)
ClaimBox(i, bx) == bx[2][1] = "r" \/ StepOwn \/ cs[i].by \in {"m", "y"}
ClaimAt(a, b) ==
  Claims /\ \E i \in DCom(a) : \E bx \in cs[i].boxes :
    /\ ClaimBox(i, bx)
    /\ bx[2] \in CurD(a) /\ (OpenCover => Covers(a, bx[2]))
    /\ IF bx[1][1] = "N" THEN bx[1][2] = b ELSE bx[1][2] \in (IF SyncClaim THEN RSync(b) ELSE RRead(b))
Judge(a, b, P) ==
  IF ~(Follows(a, P) /\ Follows(b, P) /\ (P = "D" => PointsD)) THEN [k |-> "none", u |-> 0]
  ELSE IF P = "M" THEN
    LET cr == MSec(b) \cap MKn(a) IN
    IF Max(MKn(a)) \in cr THEN [k |-> "whole", u |-> 0]
    ELSE IF cr # {} THEN [k |-> "ended", u |-> Max({Min({Pos(a, k2) : k2 \in {k3 \in MKn(a) : k3 > k1}}) : k1 \in cr})]
    ELSE [k |-> "none", u |-> 0]
  ELSE
    LET cr == {s \in NHeld(b) : DSecKnown(a, s)}
        whole(s) == s \in CurD(a) /\ (OpenCover => Covers(a, s))
        end(s) == Min((IF s \in CurD(a) THEN {} ELSE {SupPos(a, s)})
                      \cup (IF OpenCover THEN UNION {DepPos(a, t) : t \in {t2 \in Deps(a) : ~CoversT(a, s, t2)}} ELSE {}))
    IN
    IF (\E s \in cr : whole(s)) \/ ClaimAt(a, b) THEN [k |-> "whole", u |-> 0]
    ELSE IF cr # {} THEN [k |-> "ended", u |-> Max({end(s) : s \in cr})]
    ELSE [k |-> "none", u |-> 0]
JudgeC(a, b, P) == IF ~CredLog /\ st[<<a, b, P>>] # UNSET THEN st[<<a, b, P>>] ELSE Judge(a, b, P)

\* what a serves b under P from log positions lo+1..hi: covered commits b lacks
RECURSIVE SetSeq(_)
SetSeq(S) == IF S = {} THEN <<>> ELSE LET v == Min(S) IN <<v>> \o SetSeq(S \ {v})
RECURSIVE Build(_, _, _, _, _)
Build(a, P, i, hi, have) ==
  IF i > hi THEN <<>>
  ELSE LET id == log[a][i] IN
       IF cs[id].unit \in Cov(P) /\ id \notin have THEN <<id>> \o Build(a, P, i + 1, hi, have)
       ELSE Build(a, P, i + 1, hi, have)
\* a write at a derived epoch may be taken by a node holding the commits in
\* have: M's epoch it derives from, or (ReboxHead) a box of D at it
Evident(have, s) ==
  \/ s[3] \in {k \in have : cs[k].kind = "mrot"}
  \/ ReboxHead /\ \E i \in have : cs[i].unit = "D" /\ cs[i].kind # "write" /\ \E bx \in cs[i].boxes : bx[2] = s
Takes(have, id) == IF ReboxFirst /\ cs[id].kind = "write" THEN cs[id].ep[1] = "d" => Evident(have, cs[id].ep) ELSE TRUE
RECURSIVE TakesAll(_, _)
TakesAll(have, sq) == IF sq = <<>> THEN TRUE ELSE Takes(have, Head(sq)) /\ TakesAll(have \cup {Head(sq)}, Tail(sq))

Sync(a, b, P) ==
  /\ {a, b} \in Links
  /\ LET j == JudgeC(a, b, P)
         hi == IF j.k = "whole" THEN Len(log[a]) ELSE j.u
         lo == cur[<<a, b, P>>]
         new == Build(a, P, lo + 1, hi, Kn(b))
         nc == IF j.k = "whole" \/ ~CursorUntil THEN Len(log[a]) ELSE IF hi > lo THEN hi ELSE lo
     IN /\ j.k # "none"
        /\ new # <<>>
        /\ TakesAll(Kn(b), new)
        /\ log' = [log EXCEPT ![b] = @ \o new]
        /\ cur' = [cur EXCEPT ![<<a, b, P>>] = nc]
        /\ st' = IF CredLog THEN st ELSE [st EXCEPT ![<<a, b, P>>] = j]
  /\ UNCHANGED <<cs, drops>>

\* M's public key record: b, following D, is given M's rotations a holds, out
\* of any log order
PubKeyRec(a, b) ==
  /\ PubKey /\ {a, b} \in Links /\ Follows(b, "D")
  /\ MKn(a) \ Kn(b) # {}
  /\ log' = [log EXCEPT ![b] = @ \o SetSeq(MKn(a) \ Kn(b))]
  /\ UNCHANGED <<cs, cur, st, drops>>

\* a record dropped (both sides: no pair key matches): listing from the start
\* (control: resume at the log's end, as if compacted to now)
Drop(a, b) ==
  /\ {a, b} \in Links /\ drops < MaxDrop
  /\ cur' = [k \in DOMAIN cur |-> IF {k[1], k[2]} = {a, b}
                                  THEN (IF Listing THEN 0 ELSE Len(log[k[1]])) ELSE cur[k]]
  /\ st' = [k \in DOMAIN st |-> IF {k[1], k[2]} = {a, b} THEN UNSET ELSE st[k]]
  /\ drops' = drops + 1
  /\ UNCHANGED <<cs, log>>

\* ---- writes by nodes ----
New(n, c) ==
  /\ cs' = Append(cs, c)
  /\ log' = [log EXCEPT ![n] = @ \o <<Len(cs) + 1>>]
  /\ UNCHANGED <<cur, st, drops>>
\* a rotation boxes its holders at the new epoch, with the history box (the
\* rotator's earlier epochs)
HBox(out, s, n) == {<<p, s2>> : p \in out, s2 \in {s} \cup (IF Hist THEN NHeld(n) ELSE {})}

RemY ==
  /\ "remy" \in Acts /\ ~Done("mrot", "y")
  /\ New("m", Com("M", "mrot", "m", {"y"}, {"m"}, {}, {}, "-", NONE, {}, NONE, {}))
RemG ==
  /\ "remg" \in Acts /\ ~Done("rrot", "g")
  /\ New("m", Com("R", "rrot", "m", {"g"}, {"m"}, {}, {}, "-", NONE, {}, NONE, {}))

\* a rotation of D by m (derived, a fresh salt) naming dep and every departure
\* it knows, boxing the direct holders
\* (Share: random, sealed to M, D having a holder outside M)
MRotD(dep) ==
  LET id == Len(cs) + 1
      s == IF Share THEN <<"r", id, NONE>> ELSE <<"d", id, CurM("m")>>
      out == IF dep = "x" THEN Out("m") \ {<<"N", "x">>} ELSE Out("m")
  IN New("m", Com("D", "drot", "m", Deps("m") \cup (IF dep = "x" THEN {"x"} ELSE {}), {}, {},
                  HBox(out, s, "m"), IF Share THEN "rand" ELSE "salt",
                  IF Share THEN CurM("m") ELSE NONE, CurL("m"), NONE, {}))
RemX == "remx" \in Acts /\ ~Done("drot", "x") /\ MRotD("x")
\* due: a current epoch at m covers not every departure it knows, or (Blocks) is
\* derived and some holder outside M has no box at it
Lacking(s) == {p \in Out("m") : ~\E i \in DCom("m") : <<p, s>> \in cs[i].boxes}
Unreached(s) == Blocks /\ s[1] = "d" /\ Lacking(s) # {}
Due == (\E s \in CurD("m") : ~Covers("m", s) \/ Unreached(s)) /\ MRotD("-")
\* x's random rotation, sealed to M by its KEM key at the newest keyset of M x holds
XRot ==
  /\ "xrot" \in Acts /\ "x" \notin Deps("x")
  /\ ~\E i \in 1..Len(cs) : cs[i].by = "x" /\ cs[i].kind \in {"drot", "spoof"}
  /\ LET id == Len(cs) + 1
         s == <<"r", id, NONE>>
     IN New("x", Com("D", "drot", "x", Deps("x"), {}, {}, HBox(Out("x"), s, "x"),
                     "rand", MKeyCur("x"), CurL("x"), NONE, {}))
\* x's spoof: boxes itself and R at the epoch of its current salt lineage derived
\* from a made-up epoch of M (FAKE) above any real one
Spoof ==
  /\ "spoof" \in Acts /\ "x" \notin Deps("x")
  /\ ~\E i \in 1..Len(cs) : cs[i].kind = "spoof"
  /\ \E L \in CurL("x") :
       /\ cs[L].lin = "salt"
       /\ New("x", Com("D", "spoof", "x", {}, {}, {}, {<<p, <<"d", L, FAKE>>>> : p \in {<<"N", "x">>, <<"R", RCur("x")>>}},
                       "-", NONE, {}, NONE, {}))
\* m grants h read: boxes h at the current epochs (and the past ones), told to h
GrantH ==
  /\ "granth" \in Acts /\ ~Granted
  /\ LET ss == (CurD("m") \cap NHeld("m")) \cup (IF Hist THEN NHeld("m") ELSE {})
         c == Com("D", "grant", "m", {}, {}, {}, {<<<<"N", "h">>, s>> : s \in ss}, "-", NONE, {}, NONE, {})
     IN /\ cs' = Append(cs, c)
        /\ log' = [log EXCEPT !["m"] = @ \o <<Len(cs) + 1>>, !["h"] = @ \o <<Len(cs) + 1>>]
        /\ UNCHANGED <<cur, st, drops>>
\* m re-boxes the direct holders lacking a current epoch not blocked at it (moved
\* with M, or a rotation the box missed); Share: never at a derived epoch
Rebox ==
  /\ \E s \in CurD("m") \cap NHeld("m") :
       /\ Covers("m", s) /\ Lacking(s) # {} /\ ~(Share /\ s[1] = "d")
       /\ New("m", Com("D", "rebox", "m", {}, {}, {}, {<<p, s>> : p \in Lacking(s)}, "-", NONE, {}, NONE, {}))
\* content by m under a usable epoch, recording the departures it knows; at a
\* derived epoch, after a box of D at it (ReboxFirst)
Write ==
  /\ Cardinality({i \in 1..Len(cs) : cs[i].kind = "write"}) < MaxW
  /\ \E s \in Usable("m") :
       /\ IF ReboxFirst /\ ReboxHead /\ s[1] = "d" THEN Evident(Kn("m") \ MKn("m"), s) ELSE TRUE
       /\ ~Unreached(s)
       /\ New("m", Com("D", "write", "m", {}, {}, {}, {}, "-", NONE, {}, s, Deps("m")))
\* content by x, a writer outside M, under an epoch usable at it
XWrite ==
  /\ "xwrite" \in Acts /\ "x" \notin Deps("x")
  /\ Cardinality({i \in 1..Len(cs) : cs[i].kind = "write"}) < MaxW
  /\ \E s \in Usable("x") :
       New("x", Com("D", "write", "x", {}, {}, {}, {}, "-", NONE, {}, s, Deps("x")))
\* x, a reader outside M with may-grant, grants h read: boxes h at its current
\* epochs (and the past ones); h is told the locator, not the commit
XGrant ==
  /\ "xgrant" \in Acts /\ ~Granted /\ "x" \notin Deps("x")
  /\ LET ss == (CurD("x") \cap NHeld("x")) \cup (IF Hist THEN NHeld("x") ELSE {})
     IN New("x", Com("D", "grant", "x", {}, {}, {}, {<<<<"N", "h">>, s>> : s \in ss}, "-", NONE, {}, NONE, {}))

Duty == Due \/ Rebox
Carriage == \E a, b \in Nodes : PubKeyRec(a, b) \/ \E P \in Points : Sync(a, b, P)
Next ==
  \/ Carriage \/ Duty \/ Write \/ XWrite
  \/ RemY \/ RemG \/ RemX \/ XRot \/ GrantH \/ XGrant \/ Spoof
  \/ \E a, b \in Nodes : Drop(a, b)

Spec == Init /\ [][Next]_vars

\* ---- properties ----
Writes == {i \in 1..Len(cs) : cs[i].kind = "write"}
\* no service after removal: content written knowing a party's departure never
\* reaches that party's node
NoServe == \A w \in Writes : \A p \in cs[w].gone : w \notin Kn(p)
\* entitled at the end (global truth); readers must hold each write's epoch
Entitled == {"m"} \cup (IF Done("mrot", "y") THEN {} ELSE {"y"})
            \cup (IF Done("drot", "x") THEN {} ELSE {"x"})
            \cup (IF Done("rrot", "g") THEN {} ELSE {"g"})
            \cup (IF Granted THEN {"h"} ELSE {})
\* nodes linked to m through entitled nodes (the others cannot be reached)
RECURSIVE Grow(_)
Grow(S) == LET T == S \cup {n \in Entitled : \E k \in S : {k, n} \in Links} IN IF T = S THEN S ELSE Grow(T)
Reach == Grow({"m"})
Readers == Reach \ {"g"}
Quiet == ~ENABLED (Carriage \/ Duty)
\* convergence: once nothing moves, every entitled node holds every write (a
\* reader can open it) and all agree on D's current epochs
Conv == Quiet =>
  /\ \A n \in Reach : Writes \subseteq Kn(n) /\ CurD(n) = CurD("m")
  /\ \A n \in Readers : \A w \in Writes : cs[w].ep \in NHeld(n)
\* probes (must fail): h or g holds a write made knowing y's removal
ProbeH == ~\E w \in Writes : "y" \in cs[w].gone /\ w \in Kn("h")
ProbeG == ~\E w \in Writes : "y" \in cs[w].gone /\ w \in Kn("g")
\* x writes knowing y's removal (after its random rotation, under the outside rules)
ProbeXW == ~\E w \in Writes : "y" \in cs[w].gone /\ cs[w].by = "x"
\* a compact view of a trace (cfg ALIAS Alias)
Alias == [log |-> log, cs |-> [i \in 1..Len(cs) |-> <<cs[i].kind, cs[i].by, cs[i].names, cs[i].boxes, cs[i].lists, cs[i].ep, cs[i].gone>>],
          cur |-> {<<k, cur[k]>> : k \in {k2 \in DOMAIN cur : cur[k2] > 0}}]
====
