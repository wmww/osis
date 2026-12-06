---- MODULE DepJoint ----
\* The dependence proposal's parts together (notes/dependence-proposal.md):
\* epochs per role derived or random (core/test/tla/derive), store heads by
\* current write epochs (core/test/tla/heads), explicit actors, the keyed mint
\* admin, and the reconciliation: a derived write epoch's signing scalar is
\* additive (M's scalar + t), so a holder of it and of M's public key holds
\* M's write scalar; it is never boxed outside M, and a write grant to a holder
\* outside M comes with a random write rotation by the granter.
\*
\* Thing D minted with M. Roles of D: read "r" and write "w" (writers hold
\* read). Parties, all actors (KEM keys; their own epochs random):
\*   m1  admin of M, so admin of D through the record grant; M's only rotator
\*   y   writer of M, so writer of D through it; m1 may remove y from M
\*   h   direct reader of D; m1 may grant it admin (a writer outside M)
\*   x   direct reader of D; m1 or admin h may grant it write, remove it;
\*       it may leave by itself (no rotation)
\* Admin h may lower the record grant to LowerTo (0 none, 1 read).
\* Acting nodes m1, h; the store s keeps D's bag and reads M's role entries
\* (it computes derived write keys from M's keyset). Delivery is causal.
\* Crypto as access over every box ever written (as EpochDerive): a party
\* derives every salt at every epoch of M it holds; a random epoch sealed to M
\* opens with M's epoch; history boxes carry read epochs.
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS MaxM, MaxD, MaxW, MaxRot, LowerTo,
  Acts,          \* subset of {"granth","grantx","remx","selfx","remy","mrot","lower"}
  NoRecon,       \* control: grants box the current write epoch (derived too), no rotation;
                 \* derived write while a writer outside M is known; re-boxes of derived write
  StoreNoCover,  \* control: the store takes stamps under any current write epoch
  NoKeyedM,      \* control: grants do not key M first
  \* how a node outside M (h, s) judges derived epochs (notes/epoch-derivation.md)
  Named,         \* today's spec: at the greatest epoch of M a box of D names (re-boxes move it)
  Share,         \* the outside rules: only epochs published (boxed outside, or the genesis
                 \* write epoch named) are current there, never moved by M; no re-box; a
                 \* rotation of a role D shares outside M is random; m1 encrypts under a
                 \* derived epoch only where every holder outside M has it (Blocks)
  StaleByKeys,   \* a node outside M judges a derived epoch as a box to M at its epoch of
                 \* M (a departure from M it knows blocks it); else (today's spec) a
                 \* departure from M is none of D's there
  Blocks         \* Share: a derived epoch some holder outside M lacks is blocked at m1

NONE == 999
Roles == {"r", "w"}
Actors == {"m1", "h"}
Nodes == {"m1", "h", "s"}
Outsiders == {"h", "x"}

VARIABLES commits, boxes, hbox, know, writes, nid
vars == <<commits, boxes, hbox, know, writes, nid>>

\* One commit shape. type "M": a rotation of M (both roles; dep "y" removes y,
\* dep "key" publishes KEM keys). type "D": a role commit on D, rotating read
\* (kr) and/or write (kw), each "salt" (derived: salt = id), "rand" or "-";
\* dep "none", "x" (removal of x), "rec" (the lowering), "gh"/"gx" (grants).
\* type "S": x's self-removal. names: departures known to the rotator (what it
\* covers). mbr/mbw: the epoch of M a random epoch is sealed to. needs: what
\* the writer knew (causal delivery).
Com(type, id, dep, names, kr, kw, mbr, mbw, lr, lw, boxed, keyed, hist, needs) ==
  [by |-> "-", type |-> type, id |-> id, dep |-> dep, names |-> names, kr |-> kr, kw |-> kw,
   mbr |-> mbr, mbw |-> mbw, lr |-> lr, lw |-> lw, boxed |-> boxed, keyed |-> keyed,
   hist |-> hist, needs |-> needs]

Init ==
  /\ commits = { Com("M", 0, "none", {}, "-", "-", NONE, NONE, {}, {}, {"m1", "y"}, FALSE, {}, {}),
                 Com("D", 1, "none", {}, "salt", "salt", NONE, NONE, {}, {}, {}, FALSE, {}, {}) }
  /\ boxes = { <<"h", <<"d", "r", 1, 0>>>>, <<"x", <<"d", "r", 1, 0>>>> }
  /\ hbox = {}
  /\ know = [n \in Nodes |-> {0, 1}]
  /\ writes = {}
  /\ nid = 2

MCom == {c \in commits : c.type = "M"}
DCom == {c \in commits : c.type = "D"}
MById(i) == CHOOSE c \in MCom : c.id = i
K(c, r) == IF r = "r" THEN c.kr ELSE c.kw
MB(c, r) == IF r = "r" THEN c.mbr ELSE c.mbw
Ls(c, r) == IF r = "r" THEN c.lr ELSE c.lw
Done(d) == \E c \in commits : c.dep = d

\* ---- what a party can open (global, every box ever) ----
RECURSIVE MClose(_)
MClose(S) == LET T == S \cup UNION {MById(i).hist : i \in S} IN IF T = S THEN S ELSE MClose(T)
MHeld(p) == MClose({c.id : c \in {c2 \in MCom : p \in c2.boxed}})
\* M's write scalar: M's epoch, or a derived write epoch's scalar less its
\* public tweak (additive derivation)
MScal(p) == MHeld(p) \cup {b[2][4] : b \in {bb \in boxes : bb[1] = p /\ bb[2][1] = "d" /\ bb[2][2] = "w"}}
Salts(r) == {c.id : c \in {d \in DCom : K(d, r) = "salt"}}
DBase(p) ==
  {b[2] : b \in {bb \in boxes : bb[1] = p}}
  \cup {<<"d", "r", c, i>> : c \in Salts("r"), i \in MHeld(p)}
  \cup {<<"d", "w", c, i>> : c \in Salts("w"), i \in MScal(p)}
  \cup UNION {{<<"r", r, d.id>> : d \in {dd \in DCom : K(dd, r) = "rand" /\ MB(dd, r) \in MHeld(p)}} : r \in Roles}
RECURSIVE DClose(_)
DClose(S) == LET T == S \cup UNION {hb[2] : hb \in {e \in hbox : e[1] \in S}}
             IN IF T = S THEN S ELSE DClose(T)
Held(p) == DClose(DBase(p))

\* ---- a node's view ----
KnownC(n) == {c \in commits : c.id \in know[n]}
KM(n) == {c \in KnownC(n) : c.type = "M"}
CurM(n) == {c \in KM(n) : ~\E c2 \in KM(n) : c.id \in c2.lr}
Has(n, d) == \E c \in KnownC(n) : c.dep = d
XGone(n) == Has(n, "x") \/ Has(n, "sx")
YGone(n) == Has(n, "y")
RecGone(n) == Has(n, "rec")
HAdm(n) == Has(n, "gh")
XW(n) == Has(n, "gx")
Keyed(n) == \E m \in KM(n) : m.keyed
\* m1 is admin (and writer) of D through the record grant until it is lowered
Admin(n) == IF n = "m1" THEN ~RecGone(n) ELSE HAdm(n)
Toks(n) == (IF XGone(n) THEN {"x"} ELSE {}) \cup (IF YGone(n) THEN {"y"} ELSE {})
           \cup (IF RecGone(n) THEN {"rec"} ELSE {})
\* departures from role r known at n
Deps(n, r) == (IF XGone(n) /\ (r = "r" \/ XW(n)) THEN {"x"} ELSE {})
              \cup (IF YGone(n) THEN {"y"} ELSE {})
              \cup (IF RecGone(n) /\ (r = "w" \/ LowerTo = 0) THEN {"rec"} ELSE {})
RecStands(n, r) == ~RecGone(n) \/ (r = "r" /\ LowerTo = 1)
\* direct holders of r (outside M)
Out(n, r) == IF r = "r" THEN {"h"} \cup (IF XGone(n) THEN {} ELSE {"x"})
             ELSE (IF HAdm(n) THEN {"h"} ELSE {}) \cup (IF XW(n) /\ ~XGone(n) THEN {"x"} ELSE {})
KL(n, r) == {c \in KnownC(n) : c.type = "D" /\ K(c, r) # "-"}
CurL(n, r) == {L \in KL(n, r) : ~\E L2 \in KL(n, r) : L.id \in Ls(L2, r)}
\* derived epochs published outside M: boxed to a holder outside M, or the
\* genesis (its boxes outside M; its write epoch named for stores)
Pub(r) == {b[2] : b \in {bb \in boxes : bb[1] \in Outsiders /\ bb[2][1] = "d" /\ bb[2][2] = r}}
          \cup {<<"d", r, 1, 0>>}
NamedMax(r, L) == LET ks == {s[4] : s \in {s2 \in Pub(r) : s2[3] = L}}
                  IN CHOOSE k \in ks : \A k2 \in ks : k2 <= k
Conc(L, r, n) ==
  IF K(L, r) = "rand" THEN {<<"r", r, L.id>>}
  ELSE IF n = "m1" \/ ~(Named \/ Share) THEN {<<"d", r, L.id, m.id>> : m \in CurM(n)}
  ELSE IF Share THEN {s \in Pub(r) : s[3] = L.id}
  ELSE {<<"d", r, L.id, NamedMax(r, L.id)>>}
\* does secret s of lineage L cover every departure from r known at n?
Covers(L, r, s, n) ==
  \A t \in Deps(n, r) :
    CASE t = "x" -> "x" \in L.names
      [] t = "y" -> IF K(L, r) = "salt" THEN (n # "m1" /\ ~StaleByKeys) \/ "y" \in MById(s[4]).names
                    ELSE MB(L, r) = NONE \/ "y" \in MById(MB(L, r)).names
      [] t = "rec" -> K(L, r) = "rand" /\ "rec" \in L.names
\* m1 reaches every holder outside M at s: read, each is boxed there; write, s is
\* published (only the genesis epoch: no box of derived write goes outside M)
Reached(n, r, s) == ~(Share /\ Blocks) \/ n # "m1" \/ s[1] = "r" \/
  (IF r = "r" THEN \A p \in Out(n, "r") : <<p, s>> \in boxes ELSE s = <<"d", "w", 1, 0>>)
Usable(n, r) == {s \in Held(n) : \E L \in CurL(n, r) : s \in Conc(L, r, n) /\ Covers(L, r, s, n) /\ Reached(n, r, s)}
Known(s, n) == IF s[1] = "r" THEN s[3] \in know[n] ELSE s[3] \in know[n] /\ s[4] \in know[n]
HistOf(n) == {s \in Held(n) : s[2] = "r" /\ Known(s, n)}
MCovers(m, n) == ~YGone(n) \/ "y" \in m.names

\* ---- rotation rules ----
\* Options for a new epoch of r by n, given the outside holders it must box and
\* whether the record grant stands at r (after the act). Derived: n holds a
\* current covering epoch of M, the record grant stands, and (write) no holder
\* outside M. Random: sealed to M at a current covering epoch, symmetric if n
\* holds it, else to its KEM key; not sealed to M once the record grant is
\* below r. Empty: n cannot make the rotation.
Opts(n, r, out, rs) ==
  {[k |-> "salt", m |-> m.id] : m \in {mm \in CurM(n) :
       mm.id \in MHeld(n) /\ MCovers(mm, n) /\ rs /\ (r = "w" => out = {} \/ NoRecon)
       /\ (Share => Out(n, "r") = {})}}
  \cup (IF rs THEN {[k |-> "rand", m |-> m.id] : m \in {mm \in CurM(n) :
                       MCovers(mm, n) /\ (mm.id \in MHeld(n) \/ mm.keyed)}}
        ELSE {[k |-> "rand", m |-> NONE]})
NOOPT == [k |-> "-", m |-> NONE]
Sec(o, r, id) == IF o.k = "salt" THEN <<"d", r, id, o.m>> ELSE <<"r", r, id>>
RSAfter(n, r, dep) == RecStands(n, r) /\ ~(dep = "rec" /\ (r = "w" \/ LowerTo = 0))
OutAfter(n, r, dep) ==
  (Out(n, r) \ (IF dep = "x" THEN {"x"} ELSE {}))
  \cup (IF r = "w" /\ dep = "gh" THEN {"h"} ELSE {})
  \cup (IF r = "w" /\ dep = "gx" /\ ~XGone(n) THEN {"x"} ELSE {})

\* A role commit by n carrying departure or grant dep, rotating roles Rs.
RotAct(n, dep, Rs) ==
  LET names == Toks(n) \cup (IF dep \in {"x", "rec"} THEN {dep} ELSE {})
      out(r) == IF r \in Rs THEN OutAfter(n, r, dep) ELSE {}
      opts(r) == IF r \in Rs THEN Opts(n, r, OutAfter(n, r, dep), RSAfter(n, r, dep)) ELSE {NOOPT}
  IN \E o \in [Roles -> UNION {opts(r) : r \in Roles}] :
       /\ \A r \in Roles : o[r] \in opts(r)
       /\ LET c == Com("D", nid, dep, names, o["r"].k, o["w"].k,
                       IF o["r"].k = "rand" THEN o["r"].m ELSE NONE,
                       IF o["w"].k = "rand" THEN o["w"].m ELSE NONE,
                       IF "r" \in Rs THEN {L.id : L \in CurL(n, "r")} ELSE {},
                       IF "w" \in Rs THEN {L.id : L \in CurL(n, "w")} ELSE {},
                       {}, FALSE, IF "r" \in Rs THEN HistOf(n) ELSE {}, know[n])
          IN /\ commits' = commits \cup {[c EXCEPT !.by = n]}
             /\ boxes' = boxes \cup UNION {{<<p, Sec(o[r], r, nid)>> : p \in out(r)} : r \in Rs}
             /\ hbox' = IF "r" \in Rs THEN hbox \cup {<<Sec(o["r"], "r", nid), HistOf(n)>>} ELSE hbox
  /\ know' = [know EXCEPT ![n] = @ \cup {nid}]
  /\ nid' = nid + 1
  /\ UNCHANGED writes

DRoom == Cardinality(DCom) < MaxD

\* a plain rotation (a due one: a current epoch blocked or not held)
Rot(n, r) ==
  /\ Admin(n) /\ DRoom /\ Cardinality({c \in DCom : c.dep = "none"}) <= MaxRot
  /\ RotAct(n, "none", {r})

\* removal of x by an admin, rotating read and (x a writer) write
RemX(n) ==
  /\ "remx" \in Acts /\ Admin(n) /\ ~XGone(n) /\ ~Done("x") /\ DRoom
  /\ RotAct(n, "x", {"r"} \cup (IF XW(n) THEN {"w"} ELSE {}))

\* x leaves by itself: no rotation; D's writers rotate when due
SelfX ==
  /\ "selfx" \in Acts /\ ~Done("sx") /\ ~Done("x")
  /\ commits' = commits \cup {Com("S", nid, "sx", {}, "-", "-", NONE, NONE, {}, {}, {}, FALSE, {}, {})}
  /\ nid' = nid + 1
  /\ UNCHANGED <<boxes, hbox, know, writes>>

\* h lowers the record grant: a random rotation of every role M leaves
Lower ==
  /\ "lower" \in Acts /\ Admin("h") /\ ~Done("rec") /\ DRoom
  /\ RotAct("h", "rec", {"w"} \cup (IF LowerTo = 0 THEN {"r"} ELSE {}))

\* a write grant to a holder outside M: M keyed first (KeyM), a random write
\* rotation by the granter boxing the grantee (control: the current epochs)
Grant(n, who) ==
  /\ IF who = "h" THEN "granth" \in Acts /\ n = "m1" /\ ~Done("gh")
                  ELSE "grantx" \in Acts /\ ~Done("gx") /\ ~XGone(n)
  /\ Admin(n) /\ DRoom /\ (Keyed(n) \/ NoKeyedM)
  /\ IF ~NoRecon THEN RotAct(n, IF who = "h" THEN "gh" ELSE "gx", {"w"})
     ELSE /\ commits' = commits \cup {Com("D", nid, IF who = "h" THEN "gh" ELSE "gx", Toks(n),
                                          "-", "-", NONE, NONE, {}, {}, {}, FALSE, {}, know[n])}
          /\ boxes' = boxes \cup {<<who, s>> : s \in {s2 \in Held(n) :
                         \E L \in CurL(n, "w") : s2 \in Conc(L, "w", n)}}
          /\ know' = [know EXCEPT ![n] = @ \cup {nid}]
          /\ nid' = nid + 1
          /\ UNCHANGED <<hbox, writes>>

\* rotations of M by m1 (removal of y; keying; plain), both roles at once.
\* KEM keys are sticky: once published, every later epoch of M carries them.
MRot(dep) ==
  /\ Cardinality(MCom) < MaxM
  /\ CASE dep = "y"    -> "remy" \in Acts /\ ~YGone("m1")
       [] dep = "key"  -> ({"granth", "grantx"} \cap Acts # {}) /\ ~NoKeyedM /\ ~Keyed("m1")
       [] dep = "none" -> "mrot" \in Acts
  /\ LET gone == YGone("m1") \/ dep = "y"
     IN commits' = commits \cup {Com("M", nid, dep, IF gone THEN {"y"} ELSE {}, "-", "-", NONE, NONE,
                                     {m.id : m \in CurM("m1")}, {}, IF gone THEN {"m1"} ELSE {"m1", "y"},
                                     Keyed("m1") \/ dep = "key",
                                     {i \in MHeld("m1") : i \in know["m1"]}, know["m1"])}
  /\ know' = [know EXCEPT !["m1"] = @ \cup {nid}]
  /\ nid' = nid + 1
  /\ UNCHANGED <<boxes, hbox, writes>>

\* m1 re-boxes a holder outside M at a current derived epoch n holds (after M
\* rotates; random ones are boxed when made). Never a derived write epoch
\* (its scalar gives M's).
Rebox(n) ==
  /\ n = "m1" /\ Admin(n) /\ ~Share
  /\ \E r \in Roles : \E p \in Out(n, r), L \in CurL(n, r) :
       \E s \in Conc(L, r, n) :
            /\ s \in Held(n) /\ <<p, s>> \notin boxes
            /\ s[1] = "d" /\ (r = "w" => NoRecon)
            /\ boxes' = boxes \cup {<<p, s>>}
            \* new history only at an epoch not blocked
            /\ hbox' = IF r = "r" /\ Covers(L, r, s, n) THEN hbox \cup {<<s, HistOf(n)>>} ELSE hbox
  /\ UNCHANGED <<commits, know, writes, nid>>

\* h acts only once granted admin: its view before that is not tracked
Deliver(n) ==
  /\ n = "h" => Done("gh")
  /\ \E c \in commits : c.id \notin know[n] /\ c.needs \subseteq know[n]
                        /\ know' = [know EXCEPT ![n] = @ \cup {c.id}]
  /\ UNCHANGED <<commits, boxes, hbox, writes, nid>>

GoneR(n) == (IF XGone(n) THEN {"x"} ELSE {}) \cup (IF YGone(n) THEN {"y"} ELSE {})
            \cup (IF RecGone(n) /\ LowerTo = 0 THEN {"m1", "y"} ELSE {})
GoneW(n) == (IF XGone(n) /\ XW(n) THEN {"x"} ELSE {}) \cup (IF YGone(n) THEN {"y"} ELSE {})
            \cup (IF RecGone(n) THEN {"m1", "y"} ELSE {})

\* content written under a usable read epoch, knowing a departure (the only
\* writes NoLeak reads)
Write(n) ==
  /\ Admin(n) /\ Cardinality(writes) < MaxW /\ GoneR(n) # {}
  /\ \E s \in Usable(n, "r") : writes' = writes \cup {[ep |-> s, gone |-> GoneR(n)]}
  /\ UNCHANGED <<commits, boxes, hbox, know, nid>>

Next ==
  \/ \E n \in Actors : \/ \E r \in Roles : Rot(n, r)
                       \/ RemX(n) \/ Rebox(n) \/ Write(n)
                       \/ \E who \in {"h", "x"} : Grant(n, who)
  \/ SelfX \/ Lower
  \/ \E dep \in {"y", "key", "none"} : MRot(dep)
  \/ \E n \in Nodes : Deliver(n)

Spec == Init /\ [][Next]_vars

\* ---- properties ----
\* content written knowing a party's departure from read is never opened by it
NoLeak == \A wr \in writes : \A p \in wr.gone : wr.ep \notin Held(p)
\* no holder outside M ever holds M's write scalar (a role it is not entitled to)
NoMLeak == \A p \in Outsiders : MScal(p) = {}
\* the store takes stamps (and deletes) under a current write epoch covering
\* every departure from write it holds
Accept == {s \in UNION {Conc(L, "w", "s") : L \in CurL("s", "w")} :
             \E L \in CurL("s", "w") : s \in Conc(L, "w", "s") /\ (StoreNoCover \/ Covers(L, "w", s, "s"))}
\* a writer gone from write in the store's view has no secret the store takes
NoStale == \A p \in GoneW("s") : Held(p) \cap Accept = {}
\* no designated node: whoever may remove x or grant write outside M makes
\* every rotation that needs (and keys M first) with what it holds
Live == \A n \in Actors :
  /\ ("remx" \in Acts /\ Admin(n) /\ ~XGone(n)) =>
       \A r \in {"r"} \cup (IF XW(n) THEN {"w"} ELSE {}) : Opts(n, r, OutAfter(n, r, "x"), RSAfter(n, r, "x")) # {}
  /\ ("grantx" \in Acts /\ Admin(n) /\ ~XGone(n) /\ ~XW(n)) =>
       /\ Keyed(n) \/ n = "m1"
       /\ Keyed(n) => Opts(n, "w", OutAfter(n, "w", "gx"), RSAfter(n, "w", "gx")) # {}
\* every writer has an epoch of each role to use, or may make a rotation
\* giving one (departures from M, self-removal: D's writers rotate when due)
NoStuck == \A n \in Actors, r \in Roles :
  Admin(n) => (Usable(n, r) # {} \/ Opts(n, r, Out(n, r), RecStands(n, r)) # {})
\* probes (must fail)
ProbeKnowing == ~\E wr \in writes : wr.gone # {}
\* h writes knowing y's removal from M under a random read epoch it made
ProbeHRand == ~\E wr \in writes : "y" \in wr.gone /\ wr.ep[1] = "r" /\ \E c \in DCom : c.id = wr.ep[3] /\ c.by = "h"
\* h sealed a random epoch to M by its KEM key
ProbeKEM == ~\E c \in DCom : c.by = "h" /\ \E r \in Roles : MB(c, r) # NONE
ProbeStaleHeld == ~\E p \in GoneW("s") : Held(p) \cap UNION {Conc(L, "w", "s") : L \in CurL("s", "w")} # {}
\* after y's removal from M, the store takes stamps under a random write epoch
\* sealed to an epoch of M that covers it (D rotated by a writer outside M)
ProbeRemY == ~(YGone("s") /\ \E s \in Accept : s[1] = "r" /\ \E c \in DCom : c.id = s[3] /\ c.by = "h" /\ c.mbw # NONE /\ "y" \in MById(c.mbw).names)
====
