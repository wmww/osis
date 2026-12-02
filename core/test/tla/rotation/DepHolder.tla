------------------------------ MODULE DepHolder ------------------------------
(* Sealing to a dependent holder (notes/thing-addresses.md, Sealing to a    *)
(* dependent holder; spec/crypto.md §4 Holders, Dependent holder, Stale). B, a     *)
(* dependent of independent I, holds read on C. g, a writer of C that may   *)
(* rotate C and not B or I, seals B at B's key thing's keyset: I's while it *)
(* counts B dependent, B's own once it holds B's promotion (B's first       *)
(* keyset). x reads B only through I.                                        *)
(* Departures from B's readers: RemoveX (x removed from I: I rotates); and, *)
(* once B is promoted, LowerI (I lowered on B: B rotates without it). RotB: *)
(* B's admins rotate B (after RemoveX, B's box to I is stale and B rotates; *)
(* the new keyset leaves x out). g learns I's and B's keysets late and in   *)
(* any interleaving (LearnI, LearnB).                                        *)
(* Write: g writes content on C at the epoch boxing B where it holds a box *)
(* naming `box`; first, where that box is stale at g, it rotates C and seals *)
(* B at its newest held keyset of B's key thing.                            *)
(* Rule:                                                                     *)
(*   "full"    a box naming a keyset of I or B is stale once g holds a     *)
(*             later keyset of that thing, and a box naming I's keyset is  *)
(*             stale once g counts B independent;                           *)
(*   "nopromo" control: the last clause off;                                 *)
(*   "noI"     control: a box naming I's keyset is never stale for I's     *)
(*             rotations (only B's own keysets supersede).                   *)
(* NoLeak: content g writes under a box naming a keyset of thing T, once g  *)
(* holds a keyset of T made knowing x left, or once it counts B independent *)
(* and holds a keyset of B made knowing x left, is never sealed to a keyset *)
(* x opens. A departure from I reaching a box naming B's own keyset only   *)
(* through B's next keyset is the rule for any holder's holder              *)
(* (spec/crypto.md §4 Holders), not checked here.                           *)
EXTENDS Naturals, Sequences

CONSTANTS Rule, MaxB

VARIABLES iks, bks, iOnB, gI, gB, box, leak
vars == <<iks, bks, iOnB, gI, gB, box, leak>>

KnowsI == \E i \in 1..gI : ~iks[i].x
KnowsB == \E j \in 1..gB : ~bks[j].x
Opens(b) == IF b.t = "I" THEN iks[b.k].x ELSE bks[b.k].x
Prom == gB >= 1

Stale(b) ==
  \/ (b.t = "I" /\ b.k < gI /\ Rule # "noI")
  \/ (b.t = "B" /\ b.k < gB)
  \/ (b.t = "I" /\ Prom /\ Rule # "nopromo")

Target == IF Prom THEN [t |-> "B", k |-> gB] ELSE [t |-> "I", k |-> gI]

Init ==
  /\ iks = <<[x |-> TRUE]>>
  /\ bks = <<>>
  /\ iOnB = TRUE
  /\ gI = 1 /\ gB = 0
  /\ box = [t |-> "I", k |-> 1]
  /\ leak = FALSE

RemoveX ==
  /\ iks[Len(iks)].x
  /\ iks' = Append(iks, [x |-> FALSE])
  /\ UNCHANGED <<bks, iOnB, gI, gB, box, leak>>

Promote ==
  /\ bks = <<>>
  /\ bks' = <<[x |-> iks[Len(iks)].x]>>
  /\ UNCHANGED <<iks, iOnB, gI, gB, box, leak>>

LowerI ==
  /\ bks # <<>> /\ iOnB /\ Len(bks) < MaxB
  /\ iOnB' = FALSE
  /\ bks' = Append(bks, [x |-> FALSE])
  /\ UNCHANGED <<iks, gI, gB, box, leak>>

RotB ==
  /\ bks # <<>> /\ Len(bks) < MaxB
  /\ bks' = Append(bks, [x |-> iOnB /\ iks[Len(iks)].x])
  /\ UNCHANGED <<iks, iOnB, gI, gB, box, leak>>

LearnI ==
  /\ gI < Len(iks)
  /\ gI' = gI + 1
  /\ UNCHANGED <<iks, bks, iOnB, gB, box, leak>>

LearnB ==
  /\ gB < Len(bks)
  /\ gB' = gB + 1
  /\ UNCHANGED <<iks, bks, iOnB, gI, box, leak>>

Write ==
  LET b == IF Stale(box) THEN Target ELSE box IN
  /\ box' = b
  /\ leak' = (leak \/ (Opens(b) /\ ((b.t = "I" /\ KnowsI) \/ (b.t = "B" /\ KnowsB) \/ (Prom /\ KnowsB))))
  /\ UNCHANGED <<iks, bks, iOnB, gI, gB>>

Next == RemoveX \/ Promote \/ LowerI \/ RotB \/ LearnI \/ LearnB \/ Write

Spec == Init /\ [][Next]_vars

NoLeak == ~leak
=============================================================================
