---- MODULE ForkSeed ----
\* notes/forks-principle.md: which lowerings a side excludes (the seed of
\* the exclusion; everything depending on a seed is excluded with it).
\* Account X (P, Q, Z, O). P removes Q (rp, X's keyset xp carries it, read by P).
\* With Fight: Q's backdated grant made Z an admin, and Z removes P stamped
\* before rp (r2, keyset xz carries r2 and lo, read by Q): an indirect fight,
\* r2 is no seed of rp. lo: Q removes O stamped after rp, in a commit with its
\* rotation xw (read by P and Q), on a hop no fight lowers; with no fight it
\* is the ordinary race of a removed party not yet told.
\* Side p (held rp first): applies rp only. Side z (held r2 first): r2, lo.
\* No side: lo. Y's direct writers Bob and Carol; X holds read on Y.
\* Seed: "disputed" (the rule: lowerings on a hop some fight lowers that some
\* side applies and this node does not), "contested" (side-dependent on any
\* hop), "unapplied" (every held lowering not applied), "seeds" (only the
\* trust set's seeds: none here), "pernode" (the rule with fights found per
\* node by main's probes: at side p, r2 is no fight, rp's seeds void it).
\* Carry: "all" (a Y rotation carries every lowering its rotator applies),
\* "reader" (spec Carried lowerings: X is a reader, so none; a rotation
\* leaving X out records its cause, main's Left out), "cause" (as reader, and
\* the cause counts as named: held only with it). Open: "est" (a write is
\* opened and passed on only under an established epoch: the write-epoch
\* header), "held" (under any epoch the node was boxed: reading-only secrets).
EXTENDS Naturals, FiniteSets

CONSTANTS Seed, Fight, MaxW, MaxR, QY, Carry, Open

YN == {"Bob", "Carol"}
Lows == IF Fight THEN {"rp", "r2", "lo"} ELSE {"rp", "lo"}
FL == IF Fight THEN {"rp", "r2"} ELSE {"rp"}
KCar(k) == CASE k = "xp" -> {"rp"} [] k = "xz" -> {"r2", "lo"} [] k = "xw" -> {"lo"} [] OTHER -> {}
KeysOf(x) == IF x = "P" THEN {"x1", "xp", "xw"} ELSE {"x1", "xz", "xw"}
Removed(s) == IF s = "p" THEN "Q" ELSE "P"
Ks == IF Fight THEN {"xp", "xz", "xw"} ELSE {"xp", "xw"}

VARIABLES ye, re, hy, hl, hk, side, wr, cp, nr
vars == <<ye, re, hy, hl, hk, side, wr, cp, nr>>
Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]

App(n) == CASE side[n] = "p" -> {"rp"}
          [] side[n] = "z" -> {"r2"} \cup (hl[n] \cap {"lo"})
          [] OTHER -> hl[n] \cap {"lo"}
Rej(n) == CASE Seed = "disputed" -> (FL \cap hl[n]) \ App(n)
          [] Seed = "pernode" -> ((IF side[n] = "p" THEN {"rp"} ELSE FL) \cap hl[n]) \ App(n)
          [] Seed = "contested" -> ((IF Fight THEN Lows ELSE FL) \cap hl[n]) \ App(n)
          [] Seed = "unapplied" -> hl[n] \ App(n)
          [] OTHER -> {}
KDrop(n, k) == KCar(k) \cap Rej(n) # {}
RECURSIVE EDrop(_, _)
EDrop(n, e) == ye[e].carries \cap Rej(n) # {} \/ KDrop(n, ye[e].xbox)
               \/ (Carry = "cause" /\ ye[e].cause \cap Rej(n) # {})
               \/ \E j \in ye[e].lists : EDrop(n, j)
ExE(n, e) == e \in hy[n] /\ ~EDrop(n, e)
ExBox(n, r) == ExE(n, r.e) /\ r.k \in hk[n] /\ ~KDrop(n, r.k)
ExW(n, c) == ExE(n, c.e)
\* Open = "held": a node opens (and passes on) a write under any held epoch it was boxed (reading-only secrets)
CanOpen(n, c) == IF Open = "held" THEN c.e \in hy[n] ELSE ExW(n, c)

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
Blocked(n, e) == \E k \in XBoxes(n, e) : KBad(n, k)
LeftOut(n, e) == XBoxes(n, e) = {}
Due(n) == \A e \in Cur(n) : Blocked(n, e)
ResealDue(n) == SealK(n) # "none" /\ \E e \in Cur(n) : LeftOut(n, e)

Learn(n, ls) ==
  /\ hl' = [hl EXCEPT ![n] = @ \cup ls]
  /\ side' = [side EXCEPT ![n] = IF @ # "none" \/ ls \cap FL = {} THEN @
                                 ELSE IF "rp" \in ls THEN "p" ELSE "z"]

Rot(n) ==
  /\ Due(n) /\ nr[n] < MaxR
  /\ ye' = Ext(ye, [by |-> n, lists |-> Cur(n), xbox |-> SealK(n),
                    carries |-> IF Carry = "all" THEN App(n) ELSE {},
                    cause |-> IF SealK(n) = "none" THEN App(n) ELSE {}])
  /\ hy' = [hy EXCEPT ![n] = @ \cup {Len(ye) + 1}]
  /\ nr' = [nr EXCEPT ![n] = @ + 1]
  /\ UNCHANGED <<re, hl, hk, side, wr, cp>>
RecOut(n, e) == ye[e].cause \ hl[n] # {} \/ ye[e].cause \cap App(n) # {}
Reseal(n) ==
  /\ \E e \in Cur(n) : LeftOut(n, e) /\ ~RecOut(n, e) /\ SealK(n) # "none" /\
       re' = re \cup {[e |-> e, k |-> SealK(n)]}
  /\ UNCHANGED <<ye, hy, hl, hk, side, wr, cp, nr>>
Write(n) ==
  /\ Cardinality({c \in wr : c.w = n}) < MaxW
  /\ \E e \in Cur(n) : ~Blocked(n, e) /\
       wr' = wr \cup {[id |-> Cardinality(wr) + 1, w |-> n, e |-> e, ks |-> side[n]]}
  /\ UNCHANGED <<ye, re, hy, hl, hk, side, cp, nr>>
Pass(n) ==
  /\ \E c \in wr, e \in Cur(n) :
       /\ c.w # n /\ CanOpen(n, c) /\ ~Blocked(n, e) /\ e # c.e
       /\ [id |-> c.id, e |-> e] \notin cp
       /\ cp' = cp \cup {[id |-> c.id, e |-> e]}
  /\ UNCHANGED <<ye, re, hy, hl, hk, side, wr, nr>>
DeliverY(n) == \E e \in (1..Len(ye)) \ hy[n] :
  /\ ye[e].lists \subseteq hy[n] /\ ye[e].xbox \in hk[n] \cup {"none"}
  /\ hy' = [hy EXCEPT ![n] = @ \cup {e}]
  /\ Learn(n, ye[e].carries \cup (IF Carry = "cause" THEN ye[e].cause ELSE {}))
  /\ UNCHANGED <<ye, re, hk, wr, cp, nr>>
DeliverK(n) == \E k \in Ks \ hk[n] :
  /\ hk' = [hk EXCEPT ![n] = @ \cup {k}]
  /\ Learn(n, KCar(k))
  /\ UNCHANGED <<ye, re, hy, wr, cp, nr>>
\* a fight lowering may arrive alone; lo comes only in its own commit, with xw
DeliverL(n) == \E l \in FL \ hl[n] :
  /\ Learn(n, {l})
  /\ UNCHANGED <<ye, re, hy, hk, wr, cp, nr>>

Init ==
  /\ ye = [i \in {1} |-> [by |-> "0", lists |-> {}, carries |-> {}, xbox |-> "x1", cause |-> {}]]
  /\ re = {} /\ hy = [n \in YN |-> {1}] /\ hl = [n \in YN |-> {}]
  /\ hk = [n \in YN |-> {"x1"}] /\ side = [n \in YN |-> "none"]
  /\ wr = {} /\ cp = {} /\ nr = [n \in YN |-> 0]

Next == \E n \in YN : Rot(n) \/ Reseal(n) \/ Write(n) \/ Pass(n)
                     \/ DeliverY(n) \/ DeliverK(n) \/ DeliverL(n)
Spec == Init /\ [][Next]_vars

RECURSIVE Hist(_)
Hist(S) == LET T == S \cup UNION {ye[e].lists : e \in S} IN IF T = S THEN S ELSE Hist(T)
Opens(x) == Hist({e \in DOMAIN ye : ye[e].xbox \in KeysOf(x)} \cup {r.e : r \in {r \in re : r.k \in KeysOf(x)}})
Reads(x, c) == c.e \in Opens(x) \/ \E k \in cp : k.id = c.id /\ k.e \in Opens(x)

\* NoLeak: a write made on a side is read by no party that side removed
NoLeak == \A c \in wr : c.ks # "none" => ~Reads(Removed(c.ks), c)
Quiet == \A n \in YN : nr[n] <= QY
AllHeld == \A n \in YN : hy[n] = DOMAIN ye /\ hl[n] = Lows /\ hk[n] = Ks \cup {"x1"}
Settled == AllHeld /\ \A n \in YN : ~Due(n) /\ ~ResealDue(n)
Kept == Settled => \A n \in YN : 1 \in Hist(Cur(n))
LiveW == Settled => \A n \in YN : \E e \in Cur(n) : ~Blocked(n, e)
Readable == Settled => \A n \in YN, c \in wr :
              ExW(n, c) => (c.e \in Hist(Cur(n)) \/ \E k \in cp : k.id = c.id /\ k.e \in Hist(Cur(n)))
\* Shared: settled, a write made before its writer had a side exists everywhere
Shared == Settled => \A n \in YN, c \in wr : c.ks = "none" => ExW(n, c)
====
