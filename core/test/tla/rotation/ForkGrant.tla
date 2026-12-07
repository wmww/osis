---- MODULE ForkGrant ----
\* notes/forks-principle.md (Roles and keys): a grant made on one side, read
\* on the other. Account X = {P, Q, O}: P removes Q (rp), Q's side removes P
\* (r2). O administers X on both sides and is sided p. Keysets of X: x1
\* (before the fight: P, Q, O), xo (O's, made knowing rp: P and O; valid on
\* both sides, excluded at z), xq (Q's, carrying r2: Q; invalid at p). Doc Y,
\* written and rotated by Bob (sided p) and Carol (sided z); X holds nothing
\* on Y until Bob grants it read, boxing X at xo into his current epochs. At
\* Carol the grant's role stands (the walk) and its box names an excluded
\* keyset.
\* StaleRule: "rule" (a box at a keyset that waits is stale), "text" (the
\*   draft before this model: an excluded keyset counts as not held, and a box
\*   at a keyset with no held body is not stale: review finding R3).
\* Seal: "keyless" (the rule: a grant whose key part waits gives no key access
\*   there, so nobody there boxes its holder), "reseal" (the review's wording
\*   for R4: the other side seals its own keysets of X for the role).
EXTENDS Naturals, FiniteSets

CONSTANTS StaleRule, Seal, MaxR, MaxW, QY

YN == {"Bob", "Carol"}
SideOf(n) == IF n = "Bob" THEN "p" ELSE "z"
KeysOf(x) == IF x = "P" THEN {"x1", "xo"} ELSE {"x1", "xq"}
Removed(s) == IF s = "p" THEN "Q" ELSE "P"

VARIABLES ye, re, hy, hg, wr, nr
vars == <<ye, re, hy, hg, wr, nr>>
Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]

\* a keyset naming a lowering defeated at n
KDrop(n, k) == (n = "Carol" /\ k = "xo") \/ (n = "Bob" /\ k = "xq")
\* a box at k is stale at n
KBad(n, k) == CASE k = "x1" -> TRUE
              [] k = "xo" -> n = "Carol" /\ StaleRule = "rule"
              [] k = "xq" -> n = "Bob"
              [] OTHER -> FALSE
SealK(n) == IF n = "Bob" THEN "xo" ELSE "xq"
RECURSIVE EDrop(_, _)
EDrop(n, e) == KDrop(n, ye[e].xbox) \/ \E j \in ye[e].lists : EDrop(n, j)
ExE(n, e) == e \in hy[n] /\ ~EDrop(n, e)
Cur(n) == {e \in hy[n] : ExE(n, e) /\ ~\E j \in hy[n] : ExE(n, j) /\ e \in ye[j].lists}
\* the grant's boxes travel with the grant
HeldRe(n) == IF n \in hg THEN re ELSE {}
\* X holds the role wherever the grant is held; for keys only where its box is taken in
KeyHolder(n) == n \in hg /\ (Seal = "reseal" \/ ~KDrop(n, "xo"))
XBoxes(n, e) == {k \in ({ye[e].xbox} \cup {r.k : r \in {r \in HeldRe(n) : r.e = e}}) \ {"none"} : ~KDrop(n, k)}
RECURSIVE Hist(_)
Hist(S) == LET T == S \cup UNION {ye[e].lists : e \in S} IN IF T = S THEN S ELSE Hist(T)
Gives(n, e) == {j \in hy[n] : e \in Hist({j})}
\* Stale reads every held box at e and at every held epoch whose history gives e, waiting or not
SBoxes(n, e) == ({ye[j].xbox : j \in Gives(n, e)} \ {"none"}) \cup {r.k : r \in {r \in HeldRe(n) : r.e \in Gives(n, e)}}
LeftOut(n, e) == KeyHolder(n) /\ XBoxes(n, e) = {}
Blocked(n, e) == (\E k \in SBoxes(n, e) : KBad(n, k)) \/ LeftOut(n, e)
Due(n) == \A e \in Cur(n) : Blocked(n, e)

Rot(n) ==
  /\ Due(n) /\ nr[n] < MaxR
  /\ ye' = Ext(ye, [by |-> n, lists |-> Cur(n), xbox |-> IF KeyHolder(n) THEN SealK(n) ELSE "none"])
  /\ hy' = [hy EXCEPT ![n] = @ \cup {Len(ye) + 1}]
  /\ nr' = [nr EXCEPT ![n] = @ + 1]
  /\ UNCHANGED <<re, hg, wr>>
GrantX ==
  /\ hg = {}
  /\ re' = {[e |-> e, k |-> "xo"] : e \in Cur("Bob")}
  /\ hg' = {"Bob"}
  /\ UNCHANGED <<ye, hy, wr, nr>>
Write(n) ==
  /\ Cardinality({c \in wr : c.w = n}) < MaxW
  /\ \E e \in Cur(n) : ~Blocked(n, e) /\
       wr' = wr \cup {[id |-> Cardinality(wr) + 1, w |-> n, e |-> e, h |-> KeyHolder(n),
                         seen |-> HeldRe(n), unseen |-> re \ HeldRe(n),
                         seenE |-> hy[n], unseenE |-> (DOMAIN ye) \ hy[n]]}
  /\ UNCHANGED <<ye, re, hy, hg, nr>>
DeliverY(n) == \E e \in (1..Len(ye)) \ hy[n] :
  /\ ye[e].lists \subseteq hy[n]
  /\ hy' = [hy EXCEPT ![n] = @ \cup {e}]
  /\ UNCHANGED <<ye, re, hg, wr, nr>>
DeliverG == hg = {"Bob"} /\ hg' = YN /\ UNCHANGED <<ye, re, hy, wr, nr>>

Init == /\ ye = [i \in {1} |-> [by |-> "0", lists |-> {}, xbox |-> "none"]]
        /\ re = {} /\ hy = [n \in YN |-> {1}] /\ hg = {} /\ wr = {} /\ nr = [n \in YN |-> 0]
Next == GrantX \/ DeliverG \/ \E n \in YN : Rot(n) \/ Write(n) \/ DeliverY(n)
Spec == Init /\ [][Next]_vars

Opens(x, R, E) == Hist({e \in E : ye[e].xbox \in KeysOf(x)} \cup {r.e : r \in {r \in R : r.k \in KeysOf(x)}})
\* NoLeak, as ForkSeed's: a write made on a side is read by no party that side removed: with
\* X a holder for keys at its writer, through any box or epoch but those not yet at the writer;
\* with X none there, through the boxes and epochs the writer held
Reads(x, c) == IF c.h THEN c.e \in Opens(x, re \ c.unseen, (DOMAIN ye) \ c.unseenE)
               ELSE c.e \in Opens(x, c.seen, c.seenE)
NoLeak == \A c \in wr : ~Reads(Removed(SideOf(c.w)), c)
\* NoTake: nothing resting on the grant, made on side p, seals X at a keyset of the party p removed
NoTake == \A e \in DOMAIN ye : ye[e].xbox \notin {"xq"}
Quiet == \A n \in YN : nr[n] <= QY
Settled == hg = YN /\ \A n \in YN : hy[n] = DOMAIN ye /\ ~Due(n)
LiveW == Settled => \A n \in YN : \E e \in Cur(n) : ~Blocked(n, e)
Kept == Settled => \A n \in YN : 1 \in Hist(Cur(n))
====
