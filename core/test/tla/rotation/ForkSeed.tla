---- MODULE ForkSeed ----
\* notes/forks-principle.md: what a side excludes. Account X (P, Q, Z, O).
\* P removes Q (rp, X's keyset xp carries it, read by P). With Fight: Q's
\* backdated grant made Z an admin, and Z removes P stamped before rp (r2,
\* keyset xz carries r2 and lo, read by Q): an indirect fight. lo: Q removes O
\* stamped after rp, in a commit with its rotation xw (read by P and Q), on a
\* hop no fight lowers (the ordinary race of a removed party not yet told).
\* Side p (rp trusted): applies rp only. Side z (r2 held first, or both at
\* once: the walk's order): r2, lo. No side: lo. Y's writers Bob and Carol.
\* Seed (which lowerings are defeated, F less what the side applies):
\*  "stand" (the rule: F per node is the fight lowerings held and every held
\*   lowering that cannot stand beside one, main's relation; r2 is ordered
\*   before rp and lowers the hop rp rests on, so F = {rp, r2} where both are
\*   held, at either side), "pernode" (F by main's probes: at side p, r2 is
\*   no dispute, rp's seeds void it, so F = {rp}), "seeds" (the trust set's
\*   seeds only: none here), "contested" (side-dependent on any hop: lo too),
\*  "unapplied" (every held lowering not applied).
\* Carry: "cause" (the rule: a Y rotation leaving X out records its cause,
\*   and the keyset is held only with it), "reader" (spec today: the record
\*   stands only where its cause stands), "all" (a Y rotation carries every
\*   lowering its rotator applies).
\* Open: "est" (the rule: a write names its epoch; it counts only where that
\*   epoch is not excluded), "held" (no header: a write counts wherever its
\*   epoch's secret is held). Passing on always needs the epoch established
\*   (spec/crypto.md §5 Passing on).
\* Grant: "pre" (X holds read on Y, boxed in epoch 1), "preout" (X a holder
\*   from the start, left out of epoch 1 with no cause), "post" (a node with a
\*   side grants X once). GRec: a grant leaving X out records its cause (the
\*   rule) or nothing (spec today). StaleEx: Stale reads boxes whose commit is
\*   excluded (the rule) or not. LeftBlock: see Blocked (the rule) or not.
\* Store: "none" (Y's epochs travel node to node), "pending" (only through a
\*   store S that took both fight lowerings in one update, so side z, and keeps
\*   what it excludes as waiting and takes its stamps, its head counting every valid
\*   rotation's epoch: the rule), "drop" (S refuses or drops what it excludes).
EXTENDS Naturals, FiniteSets

CONSTANTS Seed, Fight, MaxW, MaxR, QY, Carry, Open, Grant, GRec, StaleEx, LeftBlock, Store

YN == {"Bob", "Carol"}
Lows == IF Fight THEN {"rp", "r2", "lo"} ELSE {"rp", "lo"}
FL == IF Fight THEN {"rp", "r2"} ELSE {"rp"}
KCar(k) == CASE k = "xp" -> {"rp"} [] k = "xz" -> {"r2", "lo"} [] k = "xw" -> {"lo"} [] OTHER -> {}
KeysOf(x) == IF x = "P" THEN {"x1", "xp", "xw"} ELSE {"x1", "xz", "xw"}
Removed(s) == IF s = "p" THEN "Q" ELSE "P"
Ks == IF Fight THEN {"xp", "xz", "xw"} ELSE {"xp", "xw"}
NoG == [by |-> "none", k |-> "none", cause |-> {}]

VARIABLES ye, re, hy, hl, hk, side, wr, cp, nr, gt, hg, hs, up
vars == <<ye, re, hy, hl, hk, side, wr, cp, nr, gt, hg, hs, up>>
Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]

App(n) == CASE side[n] = "p" -> {"rp"}
          [] side[n] = "z" -> {"r2"} \cup (hl[n] \cap {"lo"})
          [] OTHER -> hl[n] \cap {"lo"}
\* F per node by main's "cannot stand beside": the pair needs both held
FStand(n) == IF FL \subseteq hl[n] THEN FL ELSE {}
Rej(n) == CASE Seed = "stand" -> FStand(n) \ App(n)
          [] Seed = "pernode" -> ((IF side[n] = "p" THEN {"rp"} ELSE FStand(n)) \cap hl[n]) \ App(n)
          [] Seed = "contested" -> ((IF Fight THEN Lows ELSE FL) \cap hl[n]) \ App(n)
          [] Seed = "unapplied" -> hl[n] \ App(n)
          [] OTHER -> {}
\* the store: no order, so the walk's side (z), holding every lowering
RejS == IF Fight THEN {"rp"} ELSE {}

\* excluded under defeated set R: names a defeated lowering, directly or through what it names
KDropR(R, k) == KCar(k) \cap R # {}
RECURSIVE EDropR(_, _)
EDropR(R, e) == ye[e].carries \cap R # {} \/ KDropR(R, ye[e].xbox)
                \/ (Carry = "cause" /\ ye[e].cause \cap R # {})
                \/ \E j \in ye[e].lists : EDropR(R, j)
KDrop(n, k) == KDropR(Rej(n), k)
EDrop(n, e) == EDropR(Rej(n), e)
ExE(n, e) == e \in hy[n] /\ ~EDrop(n, e)
ExBox(n, r) == ExE(n, r.e) /\ r.k \in hk[n] /\ ~KDrop(n, r.k)
ExW(n, c) == ExE(n, c.e)
\* a write counts: with the header only under an epoch not excluded; without, under any held epoch
Counts(n, c) == IF Open = "held" THEN c.e \in hy[n] ELSE ExW(n, c)

GDrop(n) == KDrop(n, gt.k) \/ gt.cause \cap Rej(n) # {}
Holder(n) == Grant # "post" \/ (n \in hg /\ ~GDrop(n))

KOk(n, k) == CASE k = "x1" -> App(n) = {}
             [] k = "xw" -> k \in hk[n] /\ ~KDrop(n, k) /\ App(n) \subseteq {"lo"}
             [] k = "xp" -> k \in hk[n] /\ ~KDrop(n, k) /\ "r2" \notin App(n)
             [] k = "xz" -> k \in hk[n] /\ ~KDrop(n, k) /\ "rp" \notin App(n)
             [] OTHER -> FALSE
KBad(n, k) == k # "none" /\ ~KOk(n, k)
SealK(n) == IF KOk(n, "xp") THEN "xp" ELSE IF KOk(n, "xz") THEN "xz"
            ELSE IF KOk(n, "xw") THEN "xw" ELSE IF KOk(n, "x1") THEN "x1" ELSE "none"
Cur(n) == {e \in hy[n] : ExE(n, e) /\ ~\E j \in hy[n] : ExE(n, j) /\ e \in ye[j].lists}
XBoxes(n, e) == ({ye[e].xbox} \cup {r.k : r \in {r \in re : r.e = e /\ ExBox(n, r)}}) \ {"none"}
\* StaleEx: Stale reads every box held at e, and at every held epoch whose history gives e,
\* its commit excluded or not (exclusion decides meaning, never who can open a key)
RECURSIVE Hist(_)
Hist(S) == LET T == S \cup UNION {ye[e].lists : e \in S} IN IF T = S THEN S ELSE Hist(T)
Gives(n, e) == {j \in hy[n] : e \in Hist({j})}
SBoxes(n, e) == IF StaleEx
                THEN XBoxes(n, e) \cup ({ye[j].xbox : j \in Gives(n, e)} \ {"none"})
                     \cup {r.k : r \in {r \in re : r.e \in Gives(n, e) /\ r.k \in hk[n]}}
                ELSE XBoxes(n, e)
LeftOut(n, e) == Holder(n) /\ XBoxes(n, e) = {}
\* the causes recorded for X left out of e: by e's rotation, or by the grant (GRec)
Rec(e) == ye[e].cause \cup (IF Grant = "post" THEN gt.cause ELSE {})
\* LeftBlock: X left out of e with nothing recorded counts as boxed at x1, the keyset a
\* re-sealer told of no removal would pick: e is blocked where x1 is (it covers no departure
\* below X the node knows of), so the node rotates, never re-seals into a blocked epoch
Blocked(n, e) == \/ \E k \in SBoxes(n, e) : KBad(n, k)
                 \/ LeftBlock /\ LeftOut(n, e) /\ Rec(e) = {} /\ KBad(n, "x1")
Due(n) == \A e \in Cur(n) : Blocked(n, e)

Learn(n, ls) ==
  /\ hl' = [hl EXCEPT ![n] = @ \cup ls]
  /\ side' = [side EXCEPT ![n] = IF @ # "none" \/ ls \cap FL = {} THEN @
                                 ELSE IF ls \cap FL = {"rp"} THEN "p" ELSE "z"]

Rot(n) ==
  /\ Due(n) /\ nr[n] < MaxR
  /\ ye' = Ext(ye, [by |-> n, lists |-> Cur(n), xbox |-> IF Holder(n) THEN SealK(n) ELSE "none",
                    carries |-> IF Carry = "all" THEN App(n) ELSE {},
                    cause |-> IF Holder(n) /\ SealK(n) = "none" THEN App(n) ELSE {}])
  /\ hy' = [hy EXCEPT ![n] = @ \cup {Len(ye) + 1}]
  /\ nr' = [nr EXCEPT ![n] = @ + 1]
  /\ UNCHANGED <<re, hl, hk, side, wr, cp, gt, hg, hs, up>>
RecOut(n, e) == Rec(e) \ hl[n] # {} \/ Rec(e) \cap App(n) # {}
\* preout re-seals only at nodes with a side (a node told of no fight re-seals at x1: the
\* accepted race of a keyset made without knowing a removal, not this model's subject)
\* src: the side of the grant a box rests on ("none": X a holder from the start)
GSrc == IF Grant = "post" THEN side[gt.by] ELSE "none"
Reseal(n) ==
  /\ Grant = "preout" => side[n] # "none"
  /\ \E e \in Cur(n) : LeftOut(n, e) /\ ~RecOut(n, e) /\ SealK(n) # "none" /\ ~Blocked(n, e) /\
       re' = re \cup {[e |-> e, k |-> SealK(n), src |-> GSrc]}
  /\ UNCHANGED <<ye, hy, hl, hk, side, wr, cp, nr, gt, hg, hs, up>>
\* a node with a side grants X read on Y: boxes it at every current epoch, or leaves it out
GrantX(n) ==
  /\ Grant = "post" /\ gt.by = "none" /\ side[n] # "none"
  /\ gt' = [by |-> n, k |-> SealK(n),
            cause |-> IF GRec /\ SealK(n) = "none" THEN App(n) ELSE {}]
  /\ re' = IF SealK(n) = "none" THEN re ELSE re \cup {[e |-> e, k |-> SealK(n), src |-> side[n]] : e \in Cur(n)}
  /\ hg' = {n}
  /\ UNCHANGED <<ye, hy, hl, hk, side, wr, cp, nr, hs, up>>
Write(n) ==
  /\ Cardinality({c \in wr : c.w = n}) < MaxW
  /\ \E e \in Cur(n) : ~Blocked(n, e) /\
       wr' = wr \cup {[id |-> Cardinality(wr) + 1, w |-> n, e |-> e,
                         ks |-> side[n], h |-> Holder(n),
                         seen |-> {r \in re : r.k \in hk[n]}, unseen |-> {r \in re : r.k \notin hk[n]},
                         seenE |-> hy[n], unseenE |-> (DOMAIN ye) \ hy[n]]}
  /\ UNCHANGED <<ye, re, hy, hl, hk, side, cp, nr, gt, hg, hs, up>>
\* passing on: only what was opened under an epoch established here
Pass(n) ==
  /\ \E c \in wr, e \in Cur(n) :
       /\ c.w # n /\ ExW(n, c) /\ ~Blocked(n, e) /\ e # c.e
       /\ [id |-> c.id, e |-> e] \notin cp
       /\ cp' = cp \cup {[id |-> c.id, e |-> e]}
  /\ UNCHANGED <<ye, re, hy, hl, hk, side, wr, nr, gt, hg, hs, up>>
DeliverY(n) == \E e \in (1..Len(ye)) \ hy[n] :
  /\ Store = "none" \/ e \in hs
  /\ ye[e].lists \subseteq hy[n] /\ ye[e].xbox \in hk[n] \cup {"none"}
  /\ hy' = [hy EXCEPT ![n] = @ \cup {e}]
  /\ Learn(n, ye[e].carries \cup (IF Carry = "cause" THEN ye[e].cause ELSE {}))
  /\ UNCHANGED <<ye, re, hk, wr, cp, nr, gt, hg, hs, up>>
DeliverK(n) == \E k \in Ks \ hk[n] :
  /\ hk' = [hk EXCEPT ![n] = @ \cup {k}]
  /\ Learn(n, KCar(k))
  /\ UNCHANGED <<ye, re, hy, wr, cp, nr, gt, hg, hs, up>>
\* a fight lowering may arrive alone; lo comes only in its own commit, with xw
DeliverL(n) == \E l \in FL \ hl[n] :
  /\ Learn(n, {l})
  /\ UNCHANGED <<ye, re, hy, hk, wr, cp, nr, gt, hg, hs, up>>
\* the grant arrives with the keyset its box names and the causes it records
DeliverG(n) ==
  /\ gt.by # "none" /\ n \notin hg /\ gt.k \in hk[n] \cup {"none"}
  /\ hg' = hg \cup {n}
  /\ Learn(n, gt.cause)
  /\ UNCHANGED <<ye, re, hy, hk, wr, cp, nr, gt, hs, up>>
\* a node places its epoch at the store; the store keeps it (pending if excluded) or drops it
Upload(n) == \E e \in hy[n] \ up :
  /\ Store # "none"
  /\ up' = up \cup {e}
  /\ hs' = IF Store = "drop" /\ EDropR(RejS, e) THEN hs ELSE hs \cup {e}
  /\ UNCHANGED <<ye, re, hy, hl, hk, side, wr, cp, nr, gt, hg>>

Init ==
  /\ ye = [i \in {1} |-> [by |-> "0", lists |-> {}, carries |-> {}, cause |-> {},
                          xbox |-> IF Grant = "pre" THEN "x1" ELSE "none"]]
  /\ re = {} /\ hy = [n \in YN |-> {1}] /\ hl = [n \in YN |-> {}]
  /\ hk = [n \in YN |-> {"x1"}] /\ side = [n \in YN |-> "none"]
  /\ wr = {} /\ cp = {} /\ nr = [n \in YN |-> 0]
  /\ gt = NoG /\ hg = {} /\ hs = {1} /\ up = {1}

Next == \E n \in YN : Rot(n) \/ Reseal(n) \/ Write(n) \/ Pass(n) \/ GrantX(n) \/ Upload(n)
                     \/ DeliverY(n) \/ DeliverK(n) \/ DeliverL(n) \/ DeliverG(n)
Spec == Init /\ [][Next]_vars

Opens(x, R, E) == Hist({e \in E : ye[e].xbox \in KeysOf(x)} \cup {r.e : r \in {r \in R : r.k \in KeysOf(x)}})
\* NoLeak: a write made on a side is read by no party that side removed, through:
\* - with X a holder of Y at its writer (its keys reach the fork), any box or epoch but those
\*   already made and not yet at the writer (a box travels with the keyset it names: the race
\*   of two sides boxing one epoch);
\* - with X no holder there, the boxes and epochs its writer held, opening its own epoch.
\*   What comes later (an admin of either side giving X history it holds, a reader passing it
\*   on) is the readers' to do: the write's keys do not reach the fork.
Reads(x, c) == IF c.h
               THEN LET O == Opens(x, re \ c.unseen, (DOMAIN ye) \ c.unseenE) IN
                    c.e \in O \/ \E k \in cp : k.id = c.id /\ k.e \in O
               ELSE c.e \in Opens(x, c.seen, c.seenE)
NoLeak == \A c \in wr : c.ks # "none" => ~Reads(Removed(c.ks), c)
\* NoTake: a box resting on a grant made on a side never seals X at a keyset of the party that side removed
NoTake == \A r \in re : r.src # "none" => r.k \notin KeysOf(Removed(r.src))
Quiet == \A n \in YN : nr[n] <= QY
AllHeld == \A n \in YN : hy[n] = DOMAIN ye /\ hl[n] = Lows /\ hk[n] = Ks \cup {"x1"}
                         /\ (gt.by = "none" \/ n \in hg)
Settled == AllHeld /\ \A n \in YN : ~Due(n) /\ ~\E e \in Cur(n) : LeftOut(n, e) /\ ~RecOut(n, e) /\ SealK(n) # "none"
Kept == Settled => \A n \in YN : 1 \in Hist(Cur(n))
LiveW == Settled => \A n \in YN : \E e \in Cur(n) : ~Blocked(n, e)
Readable == Settled => \A n \in YN, c \in wr :
              Counts(n, c) => (c.e \in Hist(Cur(n)) \/ \E k \in cp : k.id = c.id /\ k.e \in Hist(Cur(n)))
\* Shared: settled, a write made before its writer had a side counts everywhere
Shared == Settled => \A n \in YN, c \in wr : c.ks = "none" => Counts(n, c)
\* Served: an epoch placed at the store is held there until every node holds it
Served == \A e \in up : e \in hs \/ \A n \in YN : e \in hy[n]
====
