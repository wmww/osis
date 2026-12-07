---- MODULE ForkCarry ----
\* Trial of the trimmed forks design (issues/forks.md, Trial build): Foreign
\* by carried contested lowering (rule 2) in place of box records, the other
\* side's keys used for nothing (rule 4), writes naming a step that does not
\* count applying nowhere (rule 5), no rule 6.
\* Account X (nodes P, Q) holds read on Y. P removes Q (rp, with X's
\* rotation xp, which carries it); Q removes P backdated (rq, xq). Y's direct
\* writers Bob and Carol (unforked accounts, boxed in every epoch of Y) learn
\* the lowerings in any order and take the side of the first they hold (held
\* first); P and Q hold their own from the start. A node holding both has the
\* other side's lowering contested.
\* Y's epochs: a rotation of Y carries the lowering its rotator applied (rule
\* 3: a lowering on X, below Y), boxes X at the rotator's side's keyset of X,
\* boxes Bob and Carol, lists and carries in its history box the rotator's
\* current epochs. Foreign at n: carries a lowering contested at n, or lists
\* a foreign epoch. A foreign epoch is opened by those it boxes, and is never
\* current, listed or carried (rule 4).
\* Steps: an admin registers its epoch of Y by a step (in the rotation commit
\* with StepWithRot, else later); a step registering a foreign epoch does
\* not count. A write names its writer's head (0: the shared pre-fork step)
\* and applies at n where that step counts; with Bind = "epoch" also only
\* where the epoch it was written under (named in its signed header) is not
\* foreign (the alternative to rule 6 tried here).
\* Passing on (spec/crypto.md \S 4): a writer re-encrypts a write that counts
\* at it and that it opened under an established epoch (a foreign one is)
\* under its own current epoch (a compaction).
EXTENDS Naturals, FiniteSets

CONSTANTS CarolAdmin, StepWithRot, Bind, PassOn, MaxW

YN == {"Bob", "Carol"}
Admins == IF CarolAdmin THEN {"Bob", "Carol"} ELSE {"Bob"}
Own(s) == IF s = "p" THEN "rp" ELSE "rq"
Party(s) == IF s = "p" THEN "P" ELSE "Q"
Other(s) == IF s = "p" THEN "q" ELSE "p"
XKey(s) == IF s = "p" THEN "xp" ELSE IF s = "q" THEN "xq" ELSE "x1"
SideOf(l) == IF l = "rp" THEN "p" ELSE "q"

VARIABLES ye,   \* Y's epochs: index -> [by, lists, xbox, carries]
          hy,   \* per Y node: epochs held
          hl,   \* per Y node: lowerings held
          side, \* per Y node: "p", "q" or "none"
          st,   \* epochs registered by a step (all nodes see steps)
          wr,   \* writes: [id, w, e, step, side]
          cp,   \* copies: [id, e]
          nr    \* per Y node: rotations of Y

vars == <<ye, hy, hl, side, st, wr, cp, nr>>

Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]

Contested(n) == IF side[n] = "none" THEN {} ELSE hl[n] \ {Own(side[n])}
RECURSIVE Foreign(_, _)
Foreign(n, e) == (ye[e].carries \cap Contested(n) # {}) \/ \E j \in ye[e].lists : Foreign(n, j)
\* X's keyset k is stale or invalid at n: x1 once n holds a lowering (its
\* rotation lists x1), the other side's keyset always
BadX(n, k) == IF k = "x1" THEN hl[n] # {} ELSE side[n] # SideOf(IF k = "xp" THEN "rp" ELSE "rq")
Cur(n) == {e \in hy[n] : ~Foreign(n, e) /\ ~\E j \in hy[n] : ~Foreign(n, j) /\ e \in ye[j].lists}
Blocked(n, e) == BadX(n, ye[e].xbox)
Due(n) == \A e \in Cur(n) : Blocked(n, e)
Head(n) == LET S == {e \in st \cap hy[n] : ~Foreign(n, e)} IN
           IF S = {} THEN 0 ELSE CHOOSE e \in S : \A f \in S : f <= e
Counts(n, c) == /\ c.e \in hy[n]
                /\ c.step = 0 \/ (c.step \in hy[n] /\ ~Foreign(n, c.step))
                /\ Bind = "epoch" => ~Foreign(n, c.e)

Learn(n, ls) ==
  /\ hl' = [hl EXCEPT ![n] = @ \cup ls]
  /\ side' = [side EXCEPT ![n] = IF @ = "none" /\ ls # {} THEN SideOf(CHOOSE l \in ls : TRUE) ELSE @]

Rot(n) ==
  /\ Due(n) /\ nr[n] < 3
  /\ LET e == [by |-> n, lists |-> Cur(n), xbox |-> XKey(side[n]),
               carries |-> IF side[n] = "none" THEN {} ELSE hl[n] \cap {Own(side[n])}]
         i == Len(ye) + 1
     IN /\ ye' = Ext(ye, e)
        /\ hy' = [hy EXCEPT ![n] = @ \cup {i}]
        /\ st' = IF StepWithRot /\ n \in Admins THEN st \cup {i} ELSE st
  /\ nr' = [nr EXCEPT ![n] = @ + 1]
  /\ UNCHANGED <<hl, side, wr, cp>>

Step(n) ==
  /\ ~StepWithRot /\ n \in Admins
  /\ \E e \in Cur(n) : ye[e].by = n /\ e \notin st /\ st' = st \cup {e}
  /\ UNCHANGED <<ye, hy, hl, side, wr, cp, nr>>

Write(n) ==
  /\ Cardinality({c \in wr : c.w = n}) < MaxW
  /\ \E e \in Cur(n) : ~Blocked(n, e) /\
       wr' = wr \cup {[id |-> Cardinality(wr) + 1, w |-> n, e |-> e, step |-> Head(n),
                       side |-> IF side[n] # "none" /\ Own(side[n]) \in hl[n] THEN side[n] ELSE "none"]}
  /\ UNCHANGED <<ye, hy, hl, side, st, cp, nr>>

Pass(n) ==
  /\ PassOn
  /\ \E c \in wr, e \in Cur(n) :
       /\ c.w # n /\ Counts(n, c) /\ ~Blocked(n, e) /\ e # c.e
       /\ [id |-> c.id, e |-> e] \notin cp
       /\ cp' = cp \cup {[id |-> c.id, e |-> e]}
  /\ UNCHANGED <<ye, hy, hl, side, st, wr, nr>>

DeliverY(n) == \E e \in (1..Len(ye)) \ hy[n] :
  /\ ye[e].lists \subseteq hy[n]
  /\ hy' = [hy EXCEPT ![n] = @ \cup {e}]
  /\ Learn(n, ye[e].carries)
  /\ UNCHANGED <<ye, st, wr, cp, nr>>
DeliverL(n) == \E l \in {"rp", "rq"} \ hl[n] :
  /\ Learn(n, {l})
  /\ UNCHANGED <<ye, hy, st, wr, cp, nr>>

Init ==
  /\ ye = [i \in {1} |-> [by |-> "0", lists |-> {}, xbox |-> "x1", carries |-> {}]]
  /\ hy = [n \in YN |-> {1}]
  /\ hl = [n \in YN |-> {}]
  /\ side = [n \in YN |-> "none"]
  /\ st = {}
  /\ wr = {}
  /\ cp = {}
  /\ nr = [n \in YN |-> 0]

Next == \E n \in YN : Rot(n) \/ Step(n) \/ Write(n) \/ Pass(n) \/ DeliverY(n) \/ DeliverL(n)
Spec == Init /\ [][Next]_vars

\* history of Y through lists (a rotation's history box carries exactly what
\* it lists: the rotator's current, not foreign, epochs)
RECURSIVE Hist(_)
Hist(S) == LET T == S \cup UNION {ye[e].lists : e \in S} IN IF T = S THEN S ELSE Hist(T)
\* what party X-node x opens: epochs boxing X at a keyset of x, and their history
Opens(x) == Hist({e \in DOMAIN ye : ye[e].xbox \in IF x = "P" THEN {"x1", "xp"} ELSE {"x1", "xq"}})
Reads(x, c) == c.e \in Opens(x) \/ \E k \in cp : k.id = c.id /\ k.e \in Opens(x)

\* NoLeak: a write made knowing its side's lowering is read by no party that
\* side removed
NoLeak == \A c \in wr : c.side # "none" => ~Reads(Party(Other(c.side)), c)
\* Quiet: each node rotates Y at most once after the fork's first
Quiet == \A n \in YN : nr[n] <= 2
AllHeld == \A n \in YN : hy[n] = DOMAIN ye /\ hl[n] = {"rp", "rq"}
Settled == AllHeld /\ ~\E n \in YN : Due(n) \/ (~StepWithRot /\ n \in Admins /\ \E e \in Cur(n) : ye[e].by = n /\ e \notin st)
\* Kept: settled, every epoch not foreign at n is n's current epoch or in its
\* history (the pre-fork epoch on both sides)
Kept == Settled => \A n \in YN, e \in DOMAIN ye : ~Foreign(n, e) => e \in Hist(Cur(n))
\* Readable: settled, every write counting at n is readable by n's later
\* holders (under an epoch in its current history, or copied there)
Readable == Settled => \A n \in YN, c \in wr :
              Counts(n, c) => (c.e \in Hist(Cur(n)) \/ \E k \in cp : k.id = c.id /\ k.e \in Hist(Cur(n)))
====
