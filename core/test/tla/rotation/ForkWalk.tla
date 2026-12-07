---- MODULE ForkWalk ----
\* notes/forks-principle.md (Roles and keys): does exclusion feed the walk?
\* The walk is given per world as two functions of the grant writes it reads
\* (G): the lowerings applied and the fork lowerings.
\* World "two" (review finding R4): fight 1 on X (rp against r2), the node
\*   sided z then choosing p. h: W's grant of admin on T to X, boxing X at the
\*   z keyset (it names r2). Fight 2 on V, which T administers: the node's own
\*   lv (through X, T) against B's backdated lb. With h read, lv applies and lb
\*   is defeated; without h, lv has no path, lb applies and fight 2 is none.
\*   The node also rotates V (a direct role): a rotation is due while no epoch
\*   of V it takes in carries the V lowering it applies, and an epoch carrying
\*   a defeated lowering is excluded.
\* World "selfref": Q's backdated grant g makes Z an admin and boxes Z at a
\*   keyset carrying Z's own r2 (g names r2). With g read, rp against r2 is a
\*   fight; without g, r2 is plainly invalid and there is none.
\* Mode "rule": the walk reads every held grant write; exclusion decides keys.
\*   "strat": the proposal before this model: F and defeated over every held
\*            part, then the reading over what is held less excluded grants;
\*   "fix":   exclusion and the walk iterated from nothing excluded.
EXTENDS Naturals, FiniteSets

CONSTANTS World, Mode, Q

VARIABLES side, vs
vars == <<side, vs>>

Grants == IF World = "two" THEN {"h"} ELSE {"g"}
Names(x) == {"r2"}
App(G) == IF World = "two"
          THEN (IF side = "p" THEN {"rp"} ELSE {"r2"}) \cup (IF "h" \in G THEN {"lv"} ELSE {"lb"})
          ELSE IF side = "z" /\ "g" \in G THEN {"r2"} ELSE {"rp"}
Fork(G) == IF World = "two"
           THEN {"rp", "r2"} \cup (IF "h" \in G THEN {"lv", "lb"} ELSE {})
           ELSE IF "g" \in G THEN {"rp", "r2"} ELSE {}
Def(G) == Fork(G) \ App(G)
Excl(D) == {x \in Grants : Names(x) \cap D # {}}

E1 == Excl(Def(Grants))
E2 == Excl(Def(Grants \ E1))
E3 == Excl(Def(Grants \ E2))
\* what the node applies, and what it excludes for
Reading == CASE Mode = "rule" -> App(Grants)
           [] Mode = "strat" -> App(Grants \ E1)
           [] OTHER -> App(Grants \ E2)
Defeated == IF Mode = "fix" THEN Def(Grants \ E2) ELSE Def(Grants)

VLow == Reading \cap {"lv", "lb"}
Taken(c) == c.car \cap Defeated = {}
Due == World = "two" /\ ~\E c \in vs : Taken(c) /\ VLow \subseteq c.car

Rot == Due /\ Cardinality(vs) <= Q /\ vs' = vs \cup {[car |-> VLow, n |-> Cardinality(vs)]} /\ UNCHANGED side
Choose == side = "z" /\ side' = "p" /\ UNCHANGED vs
Init == side = "z" /\ vs = {}
Next == Rot \/ Choose
Spec == Init /\ [][Next]_vars

\* Agree: no lowering is both applied and defeated at one node
Agree == Reading \cap Defeated = {}
\* Quiet: the node's own rotations of V settle
Quiet == Cardinality(vs) <= Q
\* Fix: the iteration reaches a fixpoint
Fix == E3 = E2
====
