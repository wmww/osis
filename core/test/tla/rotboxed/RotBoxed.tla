---- MODULE RotBoxed ----
\* What makes a derived role boxed (spec/keys.md §3 Derived and boxed roles).
\* D minted with M; one role of D, read, derived: its epoch 0 stands for the
\* epochs that move with M's. Through M: m (admin of M, so of D) and p (admin of
\* M, so of D; m may lower it to writer on M). Outside M: x, passive.
\* p grants x read, once: without history (a random read rotation boxing x and M) or a
\* freeze (x and M boxed at the derived epoch, no rotation). m's lowering of p,
\* concurrent with the grant, voids it (it needs admin) but not its boxes or
\* rotation (they need write). A grant the lowering saw stands. Writers rotate
\* read when due and by hand up to MaxHand times. A rotation supersedes every
\* epoch current at its rotator and the derived one; it boxes M, and x where
\* x's grant is valid in the rotator's view; a writer re-seals x where its
\* grant is valid and a current random epoch boxes it not. Boxes are global: a party opens
\* every box to it ever written.
EXTENDS Naturals, FiniteSets

CONSTANTS MaxHand,
  MaxC,  \* commits in all (a writer through p's stale view re-seals x for each
         \* rotation m makes before the lowering reaches p)
  Rule   \* what makes the role boxed besides a valid grant to x: "box" (a box
         \* or a rotation applies: the design), "rot" (a rotation applies),
         \* "grant" (nothing else)

Nodes == {"m", "p"}
VARIABLES commits, know, nid, hands
vars == <<commits, know, nid, hands>>

Init == commits = {} /\ know = [n \in Nodes |-> {}] /\ nid = 1 /\ hands = 0

K(n) == {c \in commits : c.id \in know[n]}
Grants(n) == {c \in K(n) : c.kind \in {"nohist", "freeze"}}
Lowering(n) == {c \in K(n) : c.kind = "lower"}
XValid(n) == \E g \in Grants(n) : \A l \in Lowering(n) : g.id \in l.needs
PAdmin(n) == Lowering(n) = {}
Rots(n) == {c \in K(n) : c.kind \in {"nohist", "rot"}}
Boxed(n) == XValid(n) \/ (Rule = "rot" /\ Rots(n) # {})
            \/ (Rule = "box" /\ \E c \in K(n) : c.box # {})
\* the derived epoch: current while no rotation is known (each supersedes it),
\* and at a boxed role only as frozen (a valid freeze grant)
Cur(n) == {c.id : c \in {c1 \in Rots(n) : ~\E c2 \in Rots(n) : c1.id \in c2.sup}}
          \cup (IF Rots(n) = {} /\ (~Boxed(n) \/ \E g \in Grants(n) : g.kind = "freeze" /\ XValid(n))
                THEN {0} ELSE {})
\* who an epoch is boxed to, by every box written
HoldsX(e) == <<"x", e>> \in UNION {c.box : c \in commits}
\* due at a boxed role: a current epoch boxing x while x holds no valid grant
\* (a box departure), or no current epoch (the derived one withdrawn)
Due(n) == Boxed(n) /\ (Cur(n) = {} \/ \E e \in Cur(n) : HoldsX(e) /\ ~XValid(n))

Add(n, c) ==
  /\ Cardinality(commits) < MaxC
  /\ commits' = commits \cup {c}
  /\ know' = [know EXCEPT ![n] = @ \cup {nid}]
  /\ nid' = nid + 1

Grant(kind) ==
  /\ PAdmin("p") /\ Grants("p") = {}
  /\ kind = "freeze" => Cur("p") = {0}
  /\ Add("p", [id |-> nid, kind |-> kind, needs |-> know["p"],
               sup |-> IF kind = "nohist" THEN Cur("p") \cup {0} ELSE {},
               box |-> {<<q, IF kind = "nohist" THEN nid ELSE 0>> : q \in {"M", "x"}}])
  /\ UNCHANGED hands

Lower ==
  /\ ~\E c \in commits : c.kind = "lower"
  /\ Add("m", [id |-> nid, kind |-> "lower", needs |-> know["m"], sup |-> {}, box |-> {}])
  /\ UNCHANGED hands

Rotate(n) ==
  /\ Due(n) \/ hands < MaxHand
  /\ hands' = IF Due(n) THEN hands ELSE hands + 1
  /\ Add(n, [id |-> nid, kind |-> "rot", needs |-> know[n], sup |-> Cur(n) \cup {0},
             box |-> {<<q, nid>> : q \in {"M"} \cup (IF XValid(n) THEN {"x"} ELSE {})}])

\* a writer re-seals x, holding a valid grant, at a current epoch not boxing it
Unsealed(n) == {e \in Cur(n) : XValid(n) /\ ~HoldsX(e) /\ e # 0}
Reseal(n) ==
  /\ Unsealed(n) # {}
  /\ Add(n, [id |-> nid, kind |-> "reseal", needs |-> know[n], sup |-> {}, box |-> {<<"x", e>> : e \in Unsealed(n)}])
  /\ UNCHANGED hands

Deliver(n) ==
  /\ \E c \in commits : c.id \notin know[n] /\ c.needs \subseteq know[n]
                        /\ know' = [know EXCEPT ![n] = @ \cup {c.id}]
  /\ UNCHANGED <<commits, nid, hands>>

Next == Grant("nohist") \/ Grant("freeze") \/ Lower \/ \E n \in Nodes : Rotate(n) \/ Reseal(n) \/ Deliver(n)
Spec == Init /\ [][Next]_vars

\* every commit delivered everywhere, nothing due, nobody to re-seal
Settled == \A n \in Nodes : know[n] = {c.id : c \in commits} /\ ~Due(n) /\ Unsealed(n) = {}
\* settled, x holds a current epoch only by a valid grant
Gone == Settled => \A n \in Nodes : ~XValid(n) => \A e \in Cur(n) : ~HoldsX(e)
\* settled, the holders through M hold a current epoch (every epoch is boxed to
\* M or derived), and so does x by a valid grant
Reach == Settled => \A n \in Nodes : Cur(n) # {} /\ (XValid(n) => \E e \in Cur(n) : HoldsX(e))
====
