---- MODULE ForkGrant ----
\* notes/forks-principle.md (Roles and keys; A box put later): grants of the
\* forked holder made on each side, and what a box put at an epoch after its
\* rotation commit does. Account X = {P, Q, O}: P removes Q (rp), Q's side
\* removes P (r2). Keysets of X: x1 (before the fight: P, Q), xo (side p's,
\* naming rp: P; valid on both sides, excluded at z), xq (side z's, naming r2:
\* Q; invalid at p). Doc Y, written and rotated by Bob (sided p) and Carol
\* (sided z), each valid on both sides. X holds nothing on Y until a node in
\* Grants grants it read, boxing X at its own side's keyset into its current
\* epochs: a box put later, in a commit that is not the epoch's rotation
\* commit. A re-seal puts one too. A grant's role stands wherever it is held;
\* it gives key access only where its box's keyset is taken in. X counts as
\* a holder wherever a grant is held: a rotation that cannot box it (its grant not
\* taken in for keys) records it left out at its keysets blocked
\* there, whose causes are the rotator's side's lowering, so the epoch names
\* that lowering (xrec) and is recorded, not left out with nothing recorded.
\* Late (what a box put later does):
\*  "names" (the rule: one naming a keyset that names a fork lowering its
\*    epoch does not name is stale, at every node holding the fight; nobody
\*    holding the fight puts one, the rotation it makes due boxes X in its
\*    rotation commit),
\*  "waits" (built before this model: stale only where its keyset waits, the
\*    other side),
\*  "sealer" (waits, and a node holding the fight puts none: the rule read at
\*    sealing only, a box put before its author held the fight never stale),
\*  "text" (a box at an excluded keyset is not stale),
\*  "exclude" (waits, and an epoch a held box of which names a keyset not
\*    taken in is excluded), "nocarry" (waits, and no history carries one).
\* Seal: "keyless" (the rule) or "reseal" (the other side seals its own
\*   keyset of X for the role).
\* Reach: Stale reads the boxes of every held epoch whose history gives the
\*   epoch (TRUE, an earlier draft) or the epoch's own (FALSE, the rule).
\* Ign: nodes that do not hold the fight at first (they hold their own side's
\*   keyset and take nothing naming the other's until they learn).
EXTENDS Naturals, FiniteSets

CONSTANTS Late, Seal, Reach, Grants, Ign, MaxR, MaxS, MaxW, QY

YN == {"Bob", "Carol"}
SideOf(n) == IF n = "Bob" THEN "p" ELSE "z"
KeysOf(x) == IF x = "P" THEN {"x1", "xo"} ELSE {"x1", "xq"}
Removed(s) == IF s = "p" THEN "Q" ELSE "P"
Member(s) == IF s = "p" THEN "P" ELSE "Q"
SealK(n) == IF n = "Bob" THEN "xo" ELSE "xq"

\* ye: Y's epochs, by rotation commit. bc: the commits putting boxes later
\* (grants and re-seals). hy, hc: what each node holds of them. kn: the nodes
\* holding the fight. wr: writes. nr, ns: rotations and re-seals made.
VARIABLES ye, bc, hy, hc, kn, wr, nr, ns
vars == <<ye, bc, hy, hc, kn, wr, nr, ns>>
Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]

Other(n, k) == k = SealK(CHOOSE m \in YN : m # n)
\* a keyset naming a lowering defeated at n
KDrop(n, k) == n \in kn /\ Other(n, k)
\* a box at k is stale at n by main's rules, and where k waits
KBad(n, k) == CASE k = "x1" -> TRUE
              [] k = "xo" -> n = "Carol" /\ Late \notin {"names", "text"}
              [] k = "xq" -> n = "Bob"
              [] OTHER -> FALSE
\* epoch e names keyset k (and so the fork lowering k names): through its
\* rotation commit's box or an epoch it lists
RECURSIVE Names(_, _)
Names(e, k) == ye[e].xbox = k \/ ye[e].xrec = k \/ \E j \in ye[e].lists : Names(j, k)
Held(n) == {i \in hc[n] : TRUE}
LateAt(n, e) == {i \in hc[n] : e \in bc[i].es}
RECURSIVE EDrop(_, _)
EDrop(n, e) == \/ KDrop(n, ye[e].xbox) \/ KDrop(n, ye[e].xrec)
               \/ \E j \in ye[e].lists : EDrop(n, j)
               \/ Late = "exclude" /\ \E i \in LateAt(n, e) : KDrop(n, bc[i].k)
Cur(n) == {e \in hy[n] : ~EDrop(n, e) /\ ~\E j \in hy[n] : ~EDrop(n, j) /\ e \in ye[j].lists}
\* a box put later that its epoch does not name
ForkStale(n, i, e) == /\ n \in kn /\ ~Names(e, bc[i].k)
                      /\ Late = "names" \/ (Late = "sealer" /\ bc[i].kn)
\* X holds the role wherever a grant is held; for keys only where its box is taken in
KeyHolder(n) == \E i \in hc[n] : bc[i].grant /\ (Seal = "reseal" \/ ~KDrop(n, bc[i].k))
HoldsX(n) == \E i \in hc[n] : bc[i].grant
OwnGrant(n) == \E i \in hc[n] : bc[i].grant /\ SideOf(bc[i].by) = SideOf(n)
BoxesAt(n, e) == ({ye[e].xbox} \ {"none"}) \cup {bc[i].k : i \in LateAt(n, e)}
XBoxes(n, e) == {k \in BoxesAt(n, e) : ~KDrop(n, k)}
RECURSIVE Hist(_)
Hist(S) == LET T == S \cup UNION {ye[e].carry : e \in S} IN IF T = S THEN S ELSE Hist(T)
Reached(n, e) == IF Reach THEN {j \in hy[n] : e \in Hist({j})} ELSE {e}
StaleAt(n, e) == \E j \in Reached(n, e) :
                   \/ ye[j].xbox # "none" /\ KBad(n, ye[j].xbox)
                   \/ \E i \in LateAt(n, j) : KBad(n, bc[i].k) \/ ForkStale(n, i, j)
LeftOut(n, e) == HoldsX(n) /\ XBoxes(n, e) = {} /\ ye[e].xrec = "none"
Blocked(n, e) == StaleAt(n, e) \/ LeftOut(n, e)
Due(n) == \E e \in Cur(n) : Blocked(n, e)

NoCarry(n) == IF Late = "nocarry" THEN {e \in Cur(n) : \E i \in LateAt(n, e) : KDrop(n, bc[i].k)} ELSE {}
Rot(n) ==
  /\ Due(n) /\ nr[n] < MaxR
  /\ ye' = Ext(ye, [by |-> n, lists |-> Cur(n), carry |-> Cur(n) \ NoCarry(n),
                    xbox |-> IF KeyHolder(n) THEN SealK(n) ELSE "none",
                    xrec |-> IF HoldsX(n) /\ ~KeyHolder(n) THEN SealK(n) ELSE "none", own |-> OwnGrant(n)])
  /\ hy' = [hy EXCEPT ![n] = @ \cup {Len(ye) + 1}]
  /\ nr' = [nr EXCEPT ![n] = @ + 1]
  /\ UNCHANGED <<bc, hc, kn, wr, ns>>
Put(n, es, g) ==
  /\ bc' = Ext(bc, [by |-> n, es |-> es, k |-> SealK(n), kn |-> n \in kn, grant |-> g])
  /\ hc' = [hc EXCEPT ![n] = @ \cup {Len(bc) + 1}]
GrantX(n) ==
  /\ n \in Grants /\ ~\E i \in DOMAIN bc : bc[i].grant /\ bc[i].by = n
  /\ Put(n, Cur(n), TRUE)
  /\ UNCHANGED <<ye, hy, kn, wr, nr, ns>>
\* a node holding the fight puts no box it reads as stale
MayPut(n, e) == ~(n \in kn /\ Late \in {"names", "sealer"} /\ ~Names(e, SealK(n)))
ReSeal(n) ==
  /\ KeyHolder(n) /\ ns[n] < MaxS
  /\ \E e \in Cur(n) : XBoxes(n, e) = {} /\ MayPut(n, e) /\ Put(n, {e}, FALSE)
  /\ ns' = [ns EXCEPT ![n] = @ + 1]
  /\ UNCHANGED <<ye, hy, kn, wr, nr>>
Write(n) ==
  /\ Cardinality({c \in wr : c.w = n}) < MaxW
  /\ \E e \in Cur(n) : ~Blocked(n, e) /\
       wr' = wr \cup {[id |-> Cardinality(wr) + 1, w |-> n, e |-> e, k |-> n \in kn,
                         reach |-> BoxesAt(n, e) # {},
                         unB |-> (DOMAIN bc) \ hc[n], unE |-> (DOMAIN ye) \ hy[n]]}
  /\ UNCHANGED <<ye, bc, hy, hc, kn, nr, ns>>
\* what names the other side's keyset brings the fight with it
DeliverY(n) == \E e \in (1..Len(ye)) \ hy[n] :
  /\ ye[e].lists \subseteq hy[n]
  /\ (Other(n, ye[e].xbox) \/ Other(n, ye[e].xrec)) => n \in kn
  /\ hy' = [hy EXCEPT ![n] = @ \cup {e}]
  /\ UNCHANGED <<ye, bc, hc, kn, wr, nr, ns>>
DeliverC(n) == \E i \in (DOMAIN bc) \ hc[n] :
  /\ Other(n, bc[i].k) => n \in kn
  /\ hc' = [hc EXCEPT ![n] = @ \cup {i}]
  /\ UNCHANGED <<ye, bc, hy, kn, wr, nr, ns>>
Learn(n) == n \notin kn /\ kn' = kn \cup {n} /\ UNCHANGED <<ye, bc, hy, hc, wr, nr, ns>>

Init == /\ ye = [i \in {1} |-> [by |-> "0", lists |-> {}, carry |-> {}, xbox |-> "none", xrec |-> "none", own |-> FALSE]]
        /\ bc = [i \in {} |-> 0]
        /\ hy = [n \in YN |-> {1}] /\ hc = [n \in YN |-> {}] /\ kn = YN \ Ign
        /\ wr = {} /\ nr = [n \in YN |-> 0] /\ ns = [n \in YN |-> 0]
Next == \E n \in YN : GrantX(n) \/ ReSeal(n) \/ Rot(n) \/ Write(n) \/ DeliverY(n) \/ DeliverC(n) \/ Learn(n)
Spec == Init /\ [][Next]_vars

Opens(x, B, E) == Hist({e \in E : ye[e].xbox \in KeysOf(x)} \cup UNION {bc[i].es : i \in {i \in B : bc[i].k \in KeysOf(x)}})
\* NoLeak: a write made holding the fight, under an epoch its writer held a box
\* to X at, is read by no party the writer's side removed, through any box or
\* epoch ever made but those that had not reached the writer. A write under
\* an epoch with no box to X at its writer is shared: each side hands it on
\* as its own.
Reads(x, c) == c.reach /\ c.e \in Opens(x, (DOMAIN bc) \ c.unB, (DOMAIN ye) \ c.unE)
NoLeak == \A c \in wr : c.k => ~Reads(Removed(SideOf(c.w)), c)
\* NoTake: no rotation boxes X on the strength of the other side's grant alone
NoTake == \A e \in DOMAIN ye : ye[e].xbox # "none" => ye[e].own
Quiet == \A n \in YN : nr[n] <= QY
Settled == /\ kn = YN /\ \A n \in Grants : \E i \in DOMAIN bc : bc[i].grant /\ bc[i].by = n
           /\ \A n \in YN : hy[n] = DOMAIN ye /\ hc[n] = DOMAIN bc /\ ~Due(n)
LiveW == Settled => \A n \in YN : \E e \in Cur(n) : ~Blocked(n, e)
\* each side's current epochs still give the epoch from before the fight
Kept == Settled => \A n \in YN : 1 \in Hist(Cur(n))
\* a side's member of X reads every write that counts on its side
Readable == Settled => \A n \in YN : (KeyHolder(n) /\ Seal = "keyless") =>
              \A c \in wr : ~EDrop(n, c.e) => c.e \in Opens(Member(SideOf(n)), hc[n], hy[n])
\* probe: some run settles with both sides' writes made
Unsettled == ~(Settled /\ Cardinality(wr) = 2 * MaxW)
====
