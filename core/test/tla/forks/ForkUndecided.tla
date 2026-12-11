---- MODULE ForkUndecided ----
\* Study copy of ForkGrant with a third node Dan, holding Y like Bob and Carol,
\* that holds the fight with no order: undecided (ds = "u") until it chooses
\* (UChoose). Undecided: the walk is the plain walk (z's roles), and both fork
\* lowerings count as not held, so every keyset naming either (xo, xq) is not
\* taken in and every epoch naming one is excluded. Dan seals X at no keyset.
\* URot: "free" (today's rotation duties: Dan rotates while a current epoch is
\* blocked, recording X left out with cause r2, which it then excludes itself),
\* "own" (an undecided node makes no `keys.0` part it would exclude), or
\* "unread" (issues/no-order-takes-the-backdaters-side.md, the thing does not
\* read: an undecided node keeps every thing in the fight's reach unread, as a
\* store does: it reads, writes, rotates, re-seals and grants nothing there.
\* The reach: X and every thing X holds a role on, so Y from when Dan holds a
\* grant of X on it).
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
\* ZRule (a grant through X's grant, notes/forks-principle.md, Build plan): a
\*   member of X on a side grants Z read on Y through a held grant of X
\*   (valid only on its own side: P on p, Q on z); it carries no box (the member
\*   holds no keys of Y by X's grant there), and Bob or Carol, holding Y, seals Z
\*   where Z's grant is taken in for keys. "none" (no such grant), "path" (the
\*   rule: taken in for keys only where the grant along its path, X's, is),
\*   "vacuous" (a grant with no box is taken in).
\* RotRule (a rotation through X's grant, notes/forks-principle.md, Roles and
\*   keys): the member of X on a side (P on p, Q on z), holding the role by a
\*   held grant of X and no secret of Y, rotates Y: it boxes X at its side's
\*   keyset and holds the secret it makes; a node taking the epoch in adds the
\*   epochs it lists to its history (History add). Invalid on the other side.
\*   "none" (no such rotation), "take" (established wherever valid), "wait"
\*   (the rule: established only where the grant on its path is taken in for
\*   keys; it waits like an excluded epoch).
EXTENDS Naturals, FiniteSets

CONSTANTS Late, Seal, Reach, Grants, Ign, MaxR, MaxS, MaxW, QY, ZRule, RotRule, URot, UChoose, Writers, EndW
\* EndW (issues/no-order-takes-the-backdaters-side.md, a fight ends when a party
\* is removed on every side): "none", or the side whose lowering wins once a
\* node holds the removal ending the fight (en): it then reads as that side,
\* its own or chosen side dropped, an undecided node decided.
VARIABLES ye, bc, hy, hc, kn, wr, nr, ns, zg, hz, zb, ds, en

YN == {"Bob", "Carol", "Dan"}
SideOf(n) == CASE en[n] -> EndW [] n = "Bob" -> "p" [] n = "Carol" -> "z" [] OTHER -> ds
KeysOf(x) == IF x = "P" THEN {"x1", "xo"} ELSE {"x1", "xq"}
Removed(s) == IF s = "p" THEN "Q" ELSE "P"
RemovedSet(s) == CASE s = "p" -> {"Q"} [] s = "z" -> {"P"} [] OTHER -> {"P", "Q"}
Member(s) == IF s = "p" THEN "P" ELSE "Q"
SealK(n) == CASE SideOf(n) = "p" -> "xo" [] SideOf(n) = "z" -> "xq" [] OTHER -> "none"

\* ye: Y's epochs, by rotation commit (mem: the side of the member of X that
\* made it through grant via, or "none"). bc: the commits putting boxes later
\* (grants and re-seals). hy, hc: what each node holds of them. kn: the nodes
\* holding the fight. wr: writes. nr, ns: rotations and re-seals made.
\* zg: grants to Z ([s: the granting member's side, path: X's grant]); hz:
\* what each node holds of them; zb: the nodes that sealed Z ([n, own: X's
\* grant on its path made on n's side]); one grant to Z per side, one seal per node.
zv == <<zg, hz, zb>>
vars == <<ye, bc, hy, hc, kn, wr, nr, ns, zg, hz, zb, ds, en>>
Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]

Other(n, k) == CASE SideOf(n) = "p" -> k = "xq" [] SideOf(n) = "z" -> k = "xo"
                [] OTHER -> k \in {"xo", "xq"}
\* a keyset naming a lowering defeated at n
KDrop(n, k) == n \in kn /\ Other(n, k)
\* a box at k is stale at n by main's rules, and where k waits
KBad(n, k) == CASE k = "x1" -> TRUE
              [] k = "xo" -> SideOf(n) \in {"z", "u"} /\ Late \notin {"names", "text"}
              [] k = "xq" -> SideOf(n) = "p" \/ (SideOf(n) = "u" /\ Late \notin {"names", "text"})
              [] OTHER -> FALSE
\* epoch e names keyset k (and so the fork lowering k names): through its
\* rotation commit's box or an epoch it lists
RECURSIVE Names(_, _)
Names(e, k) == ye[e].xbox = k \/ ye[e].xrec = k \/ \E j \in ye[e].lists : Names(j, k)
Held(n) == {i \in hc[n] : TRUE}
LateAt(n, e) == {i \in hc[n] : e \in bc[i].es}
RECURSIVE EDrop(_, _)
\* a member's epoch counts for nothing at n: invalid there, or waiting
MDrop(n, e) == ye[e].mem # "none" /\ (ye[e].mem # SideOf(n) \/ (RotRule = "wait" /\ KDrop(n, bc[ye[e].via].k)))
EDrop(n, e) == \/ KDrop(n, ye[e].xbox) \/ KDrop(n, ye[e].xrec) \/ MDrop(n, e)
               \/ \E j \in ye[e].lists : EDrop(n, j)
               \/ Late = "exclude" /\ \E i \in LateAt(n, e) : KDrop(n, bc[i].k)
Cur(n) == {e \in hy[n] : ~EDrop(n, e) /\ ~\E j \in hy[n] : ~EDrop(n, j) /\ e \in ye[j].lists}
\* a box put later that its epoch does not name
ForkStale(n, i, e) == /\ n \in kn /\ ~Names(e, bc[i].k)
                      /\ Late = "names" \/ (Late = "sealer" /\ bc[i].kn)
\* X holds the role wherever a grant is held; for keys only where its box is taken in
KeyHolder(n) == SideOf(n) # "u" /\ \E i \in hc[n] : bc[i].grant /\ (Seal = "reseal" \/ ~KDrop(n, bc[i].k))
HoldsX(n) == \E i \in hc[n] : bc[i].grant
OwnGrant(n) == \E i \in hc[n] : bc[i].grant /\ bc[i].s = SideOf(n)
BoxesAt(n, e) == ({ye[e].xbox} \ {"none"}) \cup {bc[i].k : i \in LateAt(n, e)}
XBoxes(n, e) == {k \in BoxesAt(n, e) : ~KDrop(n, k)}
RECURSIVE Hist(_)
\* what e's history gives: what its rotator carried, and for a member's epoch
\* (made holding no secret) what a node taking it in adds
Carry(e) == ye[e].carry \cup (IF ye[e].mem # "none" /\ \E n \in YN : e \in hy[n] /\ ~EDrop(n, e) THEN ye[e].lists ELSE {})
Hist(S) == LET T == S \cup UNION {Carry(e) : e \in S} IN IF T = S THEN S ELSE Hist(T)
Reached(n, e) == IF Reach THEN {j \in hy[n] : e \in Hist({j})} ELSE {e}
StaleAt(n, e) == \E j \in Reached(n, e) :
                   \/ ye[j].xbox # "none" /\ KBad(n, ye[j].xbox)
                   \/ \E i \in LateAt(n, j) : KBad(n, bc[i].k) \/ ForkStale(n, i, j)
LeftOut(n, e) == HoldsX(n) /\ XBoxes(n, e) = {} /\ ye[e].xrec = "none"
Blocked(n, e) == StaleAt(n, e) \/ LeftOut(n, e)
\* the left-out record of an undecided node names r2 (the cause of x1's block in the plain walk)
RecK(n) == IF SideOf(n) = "u" THEN "xq" ELSE SealK(n)
\* Y is in the fight's reach at n: n holds a grant of X on it
Unread(n) == URot = "unread" /\ SideOf(n) = "u" /\ HoldsX(n)
RotOK(n) == /\ URot = "free" \/ SideOf(n) # "u" \/ ~(HoldsX(n) /\ ~KeyHolder(n))
            /\ ~Unread(n)
Due(n) == \E e \in Cur(n) : Blocked(n, e)

NoCarry(n) == IF Late = "nocarry" THEN {e \in Cur(n) : \E i \in LateAt(n, e) : KDrop(n, bc[i].k)} ELSE {}
Rot(n) ==
  /\ Due(n) /\ RotOK(n) /\ nr[n] < MaxR
  /\ ye' = Ext(ye, [by |-> n, lists |-> Cur(n), carry |-> Cur(n) \ NoCarry(n),
                    xbox |-> IF KeyHolder(n) THEN SealK(n) ELSE "none",
                    xrec |-> IF HoldsX(n) /\ ~KeyHolder(n) THEN RecK(n) ELSE "none", own |-> OwnGrant(n),
                    mem |-> "none", via |-> 0, s |-> SideOf(n)])
  /\ hy' = [hy EXCEPT ![n] = @ \cup {Len(ye) + 1}]
  /\ nr' = [nr EXCEPT ![n] = @ + 1]
  /\ UNCHANGED <<en, bc, hc, kn, wr, ns, zg, hz, zb, ds>>
\* the member of X on n's side, holding what n holds, rotates through a held grant of X
MRot(n) ==
  /\ RotRule # "none" /\ ~\E e \in DOMAIN ye : ye[e].mem = SideOf(n)
  /\ \E i \in hc[n] : bc[i].grant /\
       ye' = Ext(ye, [by |-> "m", lists |-> Cur(n), carry |-> {}, xbox |-> SealK(n), xrec |-> "none",
                      own |-> TRUE, mem |-> SideOf(n), via |-> i, s |-> SideOf(n)])
  /\ UNCHANGED <<en, bc, hy, hc, kn, wr, nr, ns, zg, hz, zb, ds>>
Put(n, es, g) ==
  /\ bc' = Ext(bc, [by |-> n, es |-> es, k |-> SealK(n), kn |-> n \in kn, grant |-> g, s |-> SideOf(n)])
  /\ hc' = [hc EXCEPT ![n] = @ \cup {Len(bc) + 1}]
GrantX(n) ==
  /\ n \in Grants /\ ~\E i \in DOMAIN bc : bc[i].grant /\ bc[i].by = n
  /\ Put(n, Cur(n), TRUE)
  /\ UNCHANGED <<en, ye, hy, kn, wr, nr, ns, zg, hz, zb, ds>>
\* a node holding the fight puts no box it reads as stale
MayPut(n, e) == ~(n \in kn /\ Late \in {"names", "sealer"} /\ ~Names(e, SealK(n)))
ReSeal(n) ==
  /\ KeyHolder(n) /\ ns[n] < MaxS
  /\ \E e \in Cur(n) : XBoxes(n, e) = {} /\ MayPut(n, e) /\ Put(n, {e}, FALSE)
  /\ ns' = [ns EXCEPT ![n] = @ + 1]
  /\ UNCHANGED <<en, ye, hy, kn, wr, nr, zg, hz, zb, ds>>
Write(n) ==
  /\ n \in Writers /\ ~Unread(n)
  /\ Cardinality({c \in wr : c.w = n}) < MaxW
  /\ \E e \in Cur(n) : ~Blocked(n, e) /\
       wr' = wr \cup {[id |-> Cardinality(wr) + 1, w |-> n, s |-> SideOf(n), e |-> e, k |-> n \in kn,
                         reach |-> BoxesAt(n, e) # {}, gx |-> HoldsX(n),
                         unB |-> (DOMAIN bc) \ hc[n], unE |-> (DOMAIN ye) \ hy[n]]}
  /\ UNCHANGED <<en, ye, bc, hy, hc, kn, nr, ns, zg, hz, zb, ds>>
\* what names the other side's keyset brings the fight with it
DeliverY(n) == \E e \in (1..Len(ye)) \ hy[n] :
  /\ ye[e].lists \subseteq hy[n] /\ (ye[e].mem # "none" => ye[e].via \in hc[n])
  /\ (Other(n, ye[e].xbox) \/ Other(n, ye[e].xrec)) => n \in kn
  /\ hy' = [hy EXCEPT ![n] = @ \cup {e}]
  /\ UNCHANGED <<en, ye, bc, hc, kn, wr, nr, ns, zg, hz, zb, ds>>
DeliverC(n) == \E i \in (DOMAIN bc) \ hc[n] :
  /\ Other(n, bc[i].k) => n \in kn
  /\ hc' = [hc EXCEPT ![n] = @ \cup {i}]
  /\ UNCHANGED <<en, ye, bc, hy, kn, wr, nr, ns, zg, hz, zb, ds>>
Learn(n) == n \notin kn /\ kn' = kn \cup {n} /\ UNCHANGED <<en, ye, bc, hy, hc, wr, nr, ns, zg, hz, zb, ds>>
\* Dan's user chooses a side: one input move
Choose == UChoose /\ ds = "u" /\ ~en["Dan"] /\ ds' \in {"p", "z"} /\ UNCHANGED <<en, ye, bc, hy, hc, kn, wr, nr, ns, zg, hz, zb>>

\* Z's grant g is valid at n where its granter is a member of X on n's side,
\* and taken in for keys as ZRule says
ZValid(n, g) == SideOf(n) = g.s
ZTaken(n, g) == ZValid(n, g) /\ (ZRule = "vacuous" \/ ~KDrop(n, bc[g.path].k))
GrantZ(s) ==
  /\ ZRule # "none"
  /\ \E i \in DOMAIN bc : /\ bc[i].grant /\ ~(\E g \in zg : g.s = s)
                          /\ zg' = zg \cup {[s |-> s, path |-> i]}
  /\ UNCHANGED <<en, ye, bc, hy, hc, kn, wr, nr, ns, hz, zb, ds>>
DeliverZ(n) == \E g \in zg \ hz[n] :
  /\ g.path \in hc[n]
  /\ hz' = [hz EXCEPT ![n] = @ \cup {g}]
  /\ UNCHANGED <<en, ye, bc, hy, hc, kn, wr, nr, ns, zg, zb, ds>>
SealZ(n) == \E g \in hz[n] :
  /\ ZTaken(n, g) /\ ~(\E b \in zb : b.n = n)
  /\ zb' = zb \cup {[n |-> n, own |-> bc[g.path].s = SideOf(n)]}
  /\ UNCHANGED <<en, ye, bc, hy, hc, kn, wr, nr, ns, zg, hz, ds>>

Init == /\ ye = [i \in {1} |-> [by |-> "0", lists |-> {}, carry |-> {}, xbox |-> "none", xrec |-> "none", own |-> FALSE, mem |-> "none", via |-> 0, s |-> "0"]]
        /\ ds = "u" /\ en = [n \in YN |-> FALSE]
        /\ bc = [i \in {} |-> 0]
        /\ hy = [n \in YN |-> {1}] /\ hc = [n \in YN |-> {}] /\ kn = YN \ Ign
        /\ wr = {} /\ nr = [n \in YN |-> 0] /\ ns = [n \in YN |-> 0]
        /\ zg = {} /\ hz = [n \in YN |-> {}] /\ zb = {}
Next == \/ \E n \in YN : GrantX(n) \/ ReSeal(n) \/ Rot(n) \/ Write(n) \/ DeliverY(n) \/ DeliverC(n) \/ Learn(n)
                       \/ DeliverZ(n) \/ SealZ(n) \/ MRot(n)
        \/ \E s \in {"p", "z"} : GrantZ(s)
        \/ Choose
        \/ \E n \in YN : EndW # "none" /\ ~en[n] /\ en' = [en EXCEPT ![n] = TRUE] /\ UNCHANGED <<ye, bc, hy, hc, kn, wr, nr, ns, zg, hz, zb, ds>>
Spec == Init /\ [][Next]_vars

Opens(x, B, E) == Hist({e \in E : ye[e].xbox \in KeysOf(x) \/ (ye[e].mem # "none" /\ Member(ye[e].mem) = x)} \cup UNION {bc[i].es : i \in {i \in B : bc[i].k \in KeysOf(x)}})
\* NoLeak: a write made holding the fight, under an epoch its writer held a box
\* to X at, is read by no party the writer's side removed, through any box or
\* epoch ever made but those that had not reached the writer. A write under
\* an epoch with no box to X at its writer is shared: each side hands it on
\* as its own.
Reads(x, c) == c.reach /\ c.e \in Opens(x, (DOMAIN bc) \ c.unB, (DOMAIN ye) \ c.unE)
NoLeak == \A c \in wr : c.k => \A x \in RemovedSet(c.s) : ~Reads(x, c)
\* UNoBox: an undecided node boxes X nowhere
UNoBox == /\ \A e \in DOMAIN ye : ye[e].s = "u" => ye[e].xbox = "none"
          /\ \A i \in DOMAIN bc : bc[i].s # "u"
\* UUnread: an undecided node writes nothing on a thing in the fight's reach
UUnread == \A c \in wr : c.s = "u" => ~c.gx
\* UNoWrite: an undecided node writes nothing under an epoch reaching X
UNoWrite == \A c \in wr : c.s = "u" => ~c.reach
\* NoTake: no rotation boxes X on the strength of the other side's grant alone
NoTake == \A e \in DOMAIN ye : ye[e].xbox # "none" => ye[e].own
Quiet == \A n \in YN : nr[n] <= QY
Settled == /\ kn = YN /\ (EndW # "none" => \A n \in YN : en[n]) /\ \A n \in Grants : \E i \in DOMAIN bc : bc[i].grant /\ bc[i].by = n
           /\ \A n \in YN : hy[n] = DOMAIN ye /\ hc[n] = DOMAIN bc /\ ~(Due(n) /\ RotOK(n)) /\ ~ENABLED ReSeal(n)
LiveW == Settled => \A n \in YN : SideOf(n) # "u" => \E e \in Cur(n) : ~Blocked(n, e)
\* each side's current epochs still give the epoch from before the fight
Kept == Settled => \A n \in YN : 1 \in Hist(Cur(n))
\* a side's member of X reads every write that counts on its side
Readable == Settled => \A n \in YN : KeyHolder(n) =>
              \A c \in wr : ~EDrop(n, c.e) => c.e \in Opens(Member(SideOf(n)), hc[n], hy[n])
\* NoGain: a party reads no write of Y while no node of its side granted X: a
\* grant made on the other side, and a fight, give it nothing to read
SideGrant(s) == \E i \in DOMAIN bc : bc[i].grant /\ bc[i].s = s
NoGain == \A s \in {"p", "z"} : ~SideGrant(s) => \A c \in wr : c.e \notin Opens(Member(s), DOMAIN bc, DOMAIN ye)
\* RotLive: settled, a member's rotation through its own side's grant is taken in there
RotLive == Settled => \A n \in YN : \A e \in hy[n] :
             (ye[e].mem = SideOf(n) /\ bc[ye[e].via].s = SideOf(n)) => ~EDrop(n, e)
\* probe: some member's rotation is current somewhere
RotNever == ~\E n \in YN : \E e \in Cur(n) : ye[e].mem # "none"
\* ZNoTake: no box seals Z on the strength of the other side's grant of X,
\* one step removed (a grant across sides gives its role, no keys)
ZNoTake == \A b \in zb : b.own
\* ZLive: settled, a Z grant through its own side's grant of X is taken in for
\* keys there: the rule stalls no honest holder
ZLive == (Settled /\ \A n \in YN : hz[n] = {g \in zg : g.path \in hc[n]}) =>
           \A n \in YN : \A g \in hz[n] : (ZValid(n, g) /\ bc[g.path].s = SideOf(n)) => ZTaken(n, g)
\* probe: a Z grant through its own side's grant gets sealed somewhere
ZNever == zb = {}
\* probe: some run settles with both sides' writes made
Unsettled == ~(Settled /\ Cardinality(wr) = 2 * MaxW)
\* probe: Dan, having chosen, writes under an epoch reaching X
UChosenNever == ~\E c \in wr : c.w = "Dan" /\ c.s # "u" /\ c.reach
====
