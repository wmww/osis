---- MODULE ForkNamed ----
\* Study model (not in the repo): which sides a store serves, judging each
\* epoch by the side its own names and stated path give, against the exact
\* every-side reading and against today's enumeration bounded at B.
\*
\* Forks 1..NF; Live are those the store holds. 1..H0 are live at start
\* (fork 1 is the hostile party H's: H holds its role only where fork 1 is
\* untrusted). H may add forks (sybils removing each other) up to NF.
\* A side is the set of live forks it trusts; every set is a coherent side
\* (the worst case for enumeration).
\*
\* An epoch carries req: literals <<fork, trusted?, kind>>, kind "name" (a
\* lowering its keysets, records or listed epochs carry) or "path" (a fork on
\* its rotation commit's stated path, which holds only on one side of it).
\* Exact reading of side s: an epoch is established where every literal
\* holds; current where established and listed by no epoch established
\* there; a head where current and not blocked. The lemma under study: a
\* fork is a departure on every side from a holder every epoch of the role
\* boxes, so an epoch naming no side of a live blocking fork is blocked on
\* every side (NB: forks on holders the role does not box, blocking nothing).
\* Rule:
\*   "named"     an epoch counts at the store where it is a head on Sig(e):
\*               its own literals, every other fork untrusted (the store's
\*               default; any fixed choice does);
\*   "namesonly" control: Sig(e) from its names alone, path literals dropped;
\*   "enum"      the first B sides, fewest trusted first (today's SIDES_MAX).
\* Lemma FALSE (control): honest rotations also hold a path literal on an
\* NB fork, which blocks nothing.
\* OneSided: forks whose lowering is a departure on their untrusted side alone
\* (one side's lowering removes a key, which holds nothing sealed, or leaves
\* its holder a role at or above the epoch's: engine
\* rotation::tests_forks::a_fork_*_blocks_what_boxes_its_thing_on_every_side).
\* Their trusted side has no rotation due, and its rotators name the fork or
\* not. Duty: a node holding a fork rotates every role of the forked thing,
\* naming its side, so every fork blocks on every side.
EXTENDS Naturals, FiniteSets

CONSTANTS Rule, B, NF, H0, NB, OneSided, Duty, Rotators, Hostile, PreP, Lemma, MaxE

VARIABLES ye, live
vars == <<ye, live>>

Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]
Eps == DOMAIN ye

\* the forks blocking on side s
Blocks(s) == {f \in live \ NB : f \notin OneSided \/ Duty \/ f \notin s}
ReqF(e) == {r[1] : r \in ye[e].req}
Consistent(L) == ~\E a, b \in L : a[1] = b[1] /\ a[2] # b[2]

\* exact reading of side s (a set of trusted live forks)
Est(s, e) == \A r \in ye[e].req : (r[1] \in s) = r[2]
Current(s) == {e \in Eps : Est(s, e) /\ ~\E j \in Eps : Est(s, j) /\ e \in ye[j].lists}
Blocked(s, e) == \E f \in Blocks(s) : f \notin ReqF(e)
Head(s) == {e \in Current(s) : ~Blocked(s, e)}
AllSides == SUBSET live
ExactHead == UNION {Head(s) : s \in AllSides}

\* named: each epoch by its own side
Lits(e) == IF Rule = "namesonly" THEN {r \in ye[e].req : r[3] = "name"} ELSE ye[e].req
Own(e) == Consistent(Lits(e))
\* "namedos": a one-sided fork e names no side of read on its trusted side,
\* where it blocks nothing
Sig(e) == {r[1] : r \in {x \in Lits(e) : x[2]}}
          \cup (IF Rule = "namedos" THEN (live \cap OneSided) \ ReqF(e) ELSE {})
NamedHead == {e \in Eps : Own(e) /\ e \in Head(Sig(e))}

\* enum: the first B sides, fewest trusted first, ties by code
RECURSIVE Code(_)
Code(s) == IF s = {} THEN 0 ELSE LET f == CHOOSE x \in s : TRUE IN 2^f + Code(s \ {f})
Key(s) == Cardinality(s) * 2^(NF + 1) + Code(s)
Tried == {s \in AllSides : Cardinality({t \in AllSides : Key(t) < Key(s)}) < B}
EnumHead == UNION {Head(s) : s \in Tried}

StoreHead == IF Rule = "enum" THEN EnumHead ELSE NamedHead

\* Delete under head key of epoch k of an entry of epoch x: some side with k
\* at its head takes x, or no side takes x
ExactDel(k, x) == (\E s \in AllSides : k \in Head(s) /\ Est(s, x)) \/ ~\E s \in AllSides : Est(s, x)
NamedDel(k, x) == (Own(x) /\ Est(Sig(k), x)) \/ ~(Own(x) /\ Est(Sig(x), x))
EnumDel(k, x) == (\E s \in Tried : k \in Head(s) /\ Est(s, x)) \/ ~\E s \in Tried : Est(s, x)
StoreDel(k, x) == IF Rule = "enum" THEN EnumDel(k, x) ELSE NamedDel(k, x)

Init ==
  /\ live = 1..H0
  /\ ye = IF PreP
          THEN <<[by |-> "0", req |-> {}, lists |-> {}],
                 [by |-> "P", req |-> {<<1, TRUE, "path">>}, lists |-> {1}]>>
          ELSE <<[by |-> "0", req |-> {}, lists |-> {}]>>

\* an honest rotator of side s names its side of every live fork blocking
\* there, and of a one-sided fork not blocking there or not
Honest == \E s0 \in Rotators, withPath \in BOOLEAN, more \in BOOLEAN :
  LET s == s0 \cap live IN
  /\ (Lemma => ~withPath)
  /\ Len(ye) < MaxE
  /\ ye' = Ext(ye, [by |-> "R",
                    req |-> {<<f, f \in s, "name">> : f \in Blocks(s) \cup (IF more THEN live \cap OneSided ELSE {})}
                            \cup (IF withPath THEN {<<f, f \in s, "path">> : f \in NB \cap live} ELSE {}),
                    lists |-> Current(s)])
  /\ UNCHANGED live

\* H: valid only where fork 1 is untrusted; names any literals of other live
\* forks; lists nothing or any one epoch
HostileRot == Hostile /\ Len(ye) < MaxE /\
  \E L \in SUBSET {<<f, b, "name">> : f \in live \ {1}, b \in BOOLEAN} :
  \E ls \in {{}} \cup {{e} : e \in Eps} :
    /\ ye' = Ext(ye, [by |-> "H", req |-> {<<1, FALSE, "path">>} \cup L, lists |-> ls])
    /\ UNCHANGED live

AddFork == Hostile /\ \E f \in 1..NF : f \notin live /\ \A g \in 1..f - 1 : g \in live
  /\ live' = live \cup {f} /\ UNCHANGED ye

Next == Honest \/ HostileRot \/ AddFork
Spec == Init /\ [][Next]_vars

\* property 6, head half: every side's head is a store head, and nothing else
Served == ExactHead \subseteq StoreHead
NoExtra == StoreHead \subseteq ExactHead
\* property 6, delete half
DelExact == \A k \in StoreHead, x \in Eps : StoreDel(k, x) = ExactDel(k, x)
\* cost: named judges one reading per distinct own side among held epochs
NamedCost == Cardinality({Sig(e) : e \in Eps}) <= Len(ye)
====
