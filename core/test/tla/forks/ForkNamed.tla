---- MODULE ForkNamed ----
\* issues/store-sides-found.md: which sides a node keeping a thing in a blind
\* store (or holding it pending) serves, judging each operation by the side its
\* own epoch or commit names, against the exact every-side reading and against
\* the enumeration bounded at B.
\*
\* Forks 1..NF; live are those the node holds. 1..H0 are live at start (fork 1
\* is the hostile party H's: H holds its role only where fork 1 is untrusted).
\* H may add forks (sybils removing each other) up to NF. A side is the set of
\* live forks it trusts; every set is a coherent side (the worst case).
\*
\* An epoch or role entry carries req: literals <<fork, trusted?, kind>>, kind
\* "name" (a lowering its keysets, records or listed epochs carry) or "path" (a
\* fork on its commit's stated path, which holds only on one side of it).
\* Exact reading of side s: an epoch is established where every literal holds;
\* current where established and listed by no epoch established there; a head
\* where current and not blocked by a fork it names no side of (a path literal
\* names nothing). A role entry is valid where every literal holds.
\*
\* Blocking: a fork is a departure on every side from a holder every epoch of
\* the role boxes (the lemma), so an epoch naming no side of a blocking fork is
\* blocked on every side. NB: forks reaching the thing on holders the role does
\* not box, blocking nothing. OneSided: forks whose lowering is a departure on
\* their untrusted side alone (a key's removal, a lowering to a role); with Duty
\* (a node holding a fork rotates every role of the forked thing naming its
\* side) they block on every side.
\*
\* The node: dflt, any fixed trust of what an epoch does not name (a store's
\* own reading, or a pending node's recorded sides): chosen at Init, so every
\* invariant holds for every choice.
\*
\* Rule:
\*   "named"     each epoch at its own side Side(Lits(e)): its literals, dflt
\*               elsewhere;
\*   "namesonly" control: path literals dropped;
\*   "enum"      the first B sides, fewest trusted first (SIDES_MAX).
\* Sup (named): which epochs supersede e at the node:
\*   "side"   those established on e's own side (dflt for what e does not name);
\*   "within" those whose literals agree with e's and name no fork e does not.
\* Del (named): a Delete under head key k of an entry x:
\*   "key"   x established on k's own side, or on none of its own;
\*   "join"  k a head and x established on the side of both their literals.
\* HeadRule: "head" (the store drops every blocked epoch), "current" (control:
\* it keeps an epoch only the Duty blocks), "derived" (control: it keeps a
\* blocked one: a derived role's head read from its roots' keysets, a derived
\* epoch's names and blocking being its root's).
\* Carry: honest rotations name NB forks too (a lowering below the thing they
\* carry, no duty on it). Lemma FALSE (control): honest rotations also hold a
\* path literal on an NB fork, which blocks nothing.
\* PF: the forks a peer's role on the thing depends on (it holds sync where it
\* trusts none of them).
EXTENDS Naturals, FiniteSets

CONSTANTS Rule, B, NF, H0, NB, OneSided, Duty, Rotators, Hostile, PreP, Lemma,
          MaxE, MaxR, Sup, Del, HeadRule, Carry, PF

VARIABLES ye, rc, live, dflt
vars == <<ye, rc, live, dflt>>

Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]
Eps == DOMAIN ye
Rcs == DOMAIN rc

\* the forks blocking on side s
Blocks(s) == {f \in live \ NB : f \notin OneSided \/ Duty \/ f \notin s}
ReqF(L) == {r[1] : r \in L}
\* Named(e): whose sides e names (a path literal names nothing: the duty blocks it)
Named(e) == {r[1] : r \in {x \in ye[e].req : x[3] = "name"}}
Consistent(L) == ~\E a, b \in L : a[1] = b[1] /\ a[2] # b[2]
Holds(s, L) == \A r \in L : (r[1] \in s) = r[2]

\* exact reading of side s (a set of trusted live forks)
Est(s, e) == Holds(s, ye[e].req)
Current(s) == {e \in Eps : Est(s, e) /\ ~\E j \in Eps : Est(s, j) /\ e \in ye[j].lists}
Blocked(s, e) == \E f \in Blocks(s) : f \notin Named(e)
Head(s) == {e \in Current(s) : ~Blocked(s, e)}
Gives(s, c) == Holds(s, rc[c].req)
AllSides == SUBSET live
ExactHead == UNION {Head(s) : s \in AllSides}

\* named: each by its own side
Lits(e) == IF Rule = "namesonly" THEN {r \in ye[e].req : r[3] = "name"} ELSE ye[e].req
Side(L) == {f \in live : IF f \in ReqF(L) THEN \E r \in L : r[1] = f /\ r[2]
                         ELSE f \in dflt}
Own(e) == Consistent(Lits(e))
\* e superseded at the node: by "side", an epoch established on e's own side;
\* by "within", one whose literals agree with e's on forks e names and name no
\* other
SupersededAt(e, L) ==
  \E j \in Eps : e \in ye[j].lists /\ Own(j) /\
    IF Sup = "side" THEN Est(Side(L), j)
    ELSE Consistent(L \cup Lits(j)) /\ ReqF(Lits(j)) \subseteq ReqF(L)
Superseded(e) == SupersededAt(e, Lits(e))
\* the store's blocking: "current" drops what only the Duty blocks
StBlocked(s, e) == \E f \in live \ NB :
  /\ f \notin Named(e)
  /\ (f \notin OneSided \/ f \notin s \/ (Duty /\ HeadRule # "current"))
NamedCur == {e \in Eps : Own(e) /\ Est(Side(Lits(e)), e) /\ ~Superseded(e)}
NamedHead == {e \in NamedCur : HeadRule = "derived" \/ ~StBlocked(Side(Lits(e)), e)}

\* enum: the first B sides, fewest trusted first, ties by code
RECURSIVE Code(_)
Code(s) == IF s = {} THEN 0 ELSE LET f == CHOOSE x \in s : TRUE IN 2^f + Code(s \ {f})
Key(s) == Cardinality(s) * 2^(NF + 1) + Code(s)
Tried == {s \in AllSides : Cardinality({t \in AllSides : Key(t) < Key(s)}) < B}
EnumHead == UNION {Head(s) : s \in Tried}

StoreHead == IF Rule = "enum" THEN EnumHead ELSE NamedHead

\* Delete under head key of epoch k of an entry whose literals are L (an
\* epoch's stamp, or a role entry): some side with k at its head takes it, or no
\* side takes it
ExactDel(k, L) == (\E s \in AllSides : k \in Head(s) /\ Holds(s, L)) \/ ~\E s \in AllSides : Holds(s, L)
NamedDel(k, L) ==
  \/ IF Del = "key" THEN Consistent(L) /\ Holds(Side(Lits(k)), L)
     ELSE LET J == Lits(k) \cup L IN
          Consistent(J) /\ ~SupersededAt(k, J) /\ ~StBlocked(Side(J), k)
  \/ ~Consistent(L)
EnumDel(k, L) == (\E s \in Tried : k \in Head(s) /\ Holds(s, L)) \/ ~\E s \in Tried : Holds(s, L)
StoreDel(k, L) == IF Rule = "enum" THEN EnumDel(k, L) ELSE NamedDel(k, L)
\* the literals an entry is judged by: an epoch's own (path ones dropped under
\* namesonly), a role entry's
EpL(x) == Lits(x)

Init ==
  /\ live = 1..H0
  /\ dflt \in SUBSET (1..NF)
  /\ rc = <<>>
  /\ ye = IF PreP
          THEN <<[by |-> "0", req |-> {}, lists |-> {}],
                 [by |-> "P", req |-> {<<1, TRUE, "path">>}, lists |-> {1}]>>
          ELSE <<[by |-> "0", req |-> {}, lists |-> {}]>>

\* an honest rotator of side s names its side of every live fork blocking
\* there, and (more) of a one-sided fork not blocking there, or with Carry of an
\* NB fork
Honest == \E s0 \in Rotators, withPath \in BOOLEAN, more \in BOOLEAN :
  LET s == s0 \cap live
      extra == IF more THEN live \cap (OneSided \cup (IF Carry THEN NB ELSE {})) ELSE {}
  IN
  /\ (Lemma => ~withPath)
  /\ Len(ye) < MaxE
  /\ ye' = Ext(ye, [by |-> "R",
                    req |-> {<<f, f \in s, "name">> : f \in Blocks(s) \cup extra}
                            \cup (IF withPath THEN {<<f, f \in s, "path">> : f \in NB \cap live} ELSE {}),
                    lists |-> Current(s)])
  /\ UNCHANGED <<rc, live, dflt>>

\* H: valid only where fork 1 is untrusted; names any literals of other live
\* forks; lists nothing or any one epoch
HostileRot == Hostile /\ Len(ye) < MaxE /\
  \E L \in SUBSET {<<f, b, "name">> : f \in live \ {1}, b \in BOOLEAN} :
  \E ls \in {{}} \cup {{e} : e \in Eps} :
    /\ ye' = Ext(ye, [by |-> "H", req |-> {<<1, FALSE, "path">>} \cup L, lists |-> ls])
    /\ UNCHANGED <<rc, live, dflt>>

\* a role entry (a grant, a lowering, any role commit on the thing) of an
\* honest writer of side s: its path rests on any live forks, each on s's side
\* of it; of H: valid where fork 1 is untrusted, naming anything
HonestEntry == Len(rc) < MaxR /\ \E s0 \in Rotators, F \in SUBSET live :
  /\ rc' = Ext(rc, [req |-> {<<f, f \in s0, "path">> : f \in F}])
  /\ UNCHANGED <<ye, live, dflt>>
HostileEntry == Hostile /\ Len(rc) < MaxR /\
  \E L \in SUBSET {<<f, b, "name">> : f \in live \ {1}, b \in BOOLEAN} :
    /\ rc' = Ext(rc, [req |-> {<<1, FALSE, "path">>} \cup L])
    /\ UNCHANGED <<ye, live, dflt>>

AddFork == Hostile /\ \E f \in 1..NF : f \notin live /\ \A g \in 1..f - 1 : g \in live
  /\ live' = live \cup {f} /\ UNCHANGED <<ye, rc, dflt>>

Next == Honest \/ HostileRot \/ HonestEntry \/ HostileEntry \/ AddFork
Spec == Init /\ [][Next]_vars

\* property 6, head half: every side's head is a store head, and nothing else
Served == ExactHead \subseteq StoreHead
NoExtra == StoreHead \subseteq ExactHead
\* property 6, delete half: stamps under any epoch, and role entries
DelExact == \A k \in StoreHead \cap ExactHead :
  /\ \A x \in Eps : StoreDel(k, EpL(x)) = ExactDel(k, ye[x].req)
  /\ \A c \in Rcs : StoreDel(k, rc[c].req) = ExactDel(k, rc[c].req)
\* an epoch's superseding entries (an outdated open is served them on every
\* side): those established on their own side
Lineage == Rule # "enum" => \A e \in Eps :
  {j \in Eps : e \in ye[j].lists /\ Own(j) /\ Est(Side(Lits(j)), j)}
    = {j \in Eps : e \in ye[j].lists /\ \E s \in AllSides : Est(s, j)}
\* whether a role commit gives: on its own side
GivesExact == Rule # "enum" => \A c \in Rcs :
  (Consistent(rc[c].req) /\ Gives(Side(rc[c].req), c)) = \E s \in AllSides : Gives(s, c)
\* a peer opening under head sync epoch e: its role on the thing on e's side
PeerRole == Rule # "enum" => \A e \in StoreHead \cap ExactHead :
  (Side(Lits(e)) \cap PF = {}) = \E s \in AllSides : e \in Head(s) /\ s \cap PF = {}
\* cost: one reading per distinct own side among held epochs and role entries
NamedCost == Cardinality({Side(Lits(e)) : e \in Eps} \cup {Side(rc[c].req) : c \in Rcs}) <= Len(ye) + Len(rc)
====
