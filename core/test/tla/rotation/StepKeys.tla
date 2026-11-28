------------------------------ MODULE StepKeys ------------------------------
(* Holder-actor sealing over step-bound keysets (notes/reachability-design: *)
(* spec/crypto.md §4 Holder actors, spec/sync-ids.md §3 Steps, §6 Head).    *)
(* M is a holder actor of A, read role. g, a writer of A holding no role on *)
(* M, grants M with no keys held (no check) and seals M by the keysets M's *)
(* step path binds, learnt by Head: a held keyset is one bound by a step on *)
(* g's path; one descends from another bound at an ancestor step; a box is *)
(* stale once g's path holds a later step binding another; a keyset bound  *)
(* only off g's path (a sibling branch) is foreign: no candidate.           *)
(* x is removed from M: by an admin (a rotation and its step at once), or  *)
(* by a writer (a rotation no step binds until an admin steps). With Rogue, *)
(* x is a removed admin: it holds the delete key of the step before its    *)
(* removal and signs a branch off it binding keysets it opens, and answers *)
(* Head with that branch. Evidence (the removal, from a node holding M's   *)
(* role entries) reaches g fairly once the removal is bound.               *)
(* PathRule: "evid" (store rule; a sibling met is judged by its steps'     *)
(*   evidence), "store" (store rule alone), "deep" (deepest path).          *)
(* Bind: steps bind keysets (else a Head answer's keyset is its answerer's  *)
(*   word, and x answers with one it opens). Cand: "head" (the head step's  *)
(*   keyset), "older" (control: no Stale, a keyset on the path stays a     *)
(*   candidate), "any" (control: no Foreign, any held step's keyset).       *)
(* TidBound: the tid commits to the sync ID (else x hands g a stub naming a *)
(*   forged sync ID of its own, whose path g cannot tell from M's).         *)
(* Invariants: NoLeak (once g's head is a step binding a keyset made       *)
(* knowing x's removal, g never seals to a keyset x opens); NoForged (g    *)
(* never seals to a forger's keyset); NoLeakAll (x opens nothing g seals   *)
(* after its removal: fails where g is behind, by design). Property Live:  *)
(* once granted, M is boxed at its newest step-bound keyset for good.      *)
EXTENDS Integers, Sequences

CONSTANTS PathRule, Bind, Cand, TidBound, Rogue, RemoveBy, MaxM, MaxR

VARIABLES ks, hs, rs, xRm, rmStep, rots, kind, pos, heldH, heldR, ev, knew,
          gks, granted, box, leak, leakAll, forged
vars == <<ks, hs, rs, xRm, rmStep, rots, kind, pos, heldH, heldR, ev, knew,
          gks, granted, box, leak, leakAll, forged>>

K(x, r) == [x |-> x, rogue |-> r]
Max(a, b) == IF a > b THEN a ELSE b
\* the newest keyset M's honest members wrote
HN == CHOOSE i \in 1..Len(ks) : ~ks[i].rogue /\ \A j \in 1..Len(ks) : ~ks[j].rogue => j <= i
\* the rogue branch forks off honest step J (the last whose delete key x held)
J == rmStep - 1
Depth(k, p) == CASE k = "h" -> p [] k = "r" -> J + p [] OTHER -> 0
BoundAt(k, p) == CASE k = "h" -> hs[p] [] k = "r" -> rs[p] [] OTHER -> 0

\* g's head after a candidate path (c, l) arrives, with what it holds then
Adopt(c, l, hH, hR, e) ==
  IF PathRule = "deep"
  THEN IF hR > 0 /\ J + hR >= hH THEN <<"r", hR>>
       ELSE IF hH > 0 THEN <<"h", hH>> ELSE <<kind, pos>>
  ELSE IF kind = "g" THEN
         IF c = "r" /\ PathRule = "evid" /\ e THEN <<kind, pos>> ELSE <<c, l>>
  ELSE IF kind = c THEN <<c, Max(pos, l)>>
  ELSE IF kind = "h" THEN
         \* a rogue branch off a step the head descends from: a child chain,
         \* unless the removal's evidence is held; else refused (the fork
         \* point's delete key is not the head's, and nobody honest endorses)
         IF pos <= J /\ ~(PathRule = "evid" /\ e) THEN <<"r", l>> ELSE <<kind, pos>>
  ELSE IF kind = "r" THEN
         IF l > J /\ PathRule = "evid" /\ e THEN <<"h", l>> ELSE <<kind, pos>>
  ELSE <<kind, pos>>

Knows(k, p) == k = "h" /\ rmStep > 0 /\ p >= rmStep

Target ==
  IF kind = "f" THEN -1
  ELSE IF kind = "g" THEN 0
  ELSE IF Cand = "any"
    THEN IF heldR > 0 /\ J + heldR >= heldH THEN rs[heldR] ELSE hs[heldH]
  ELSE IF ~Bind THEN gks
  ELSE IF Cand = "older" /\ box > 0 /\ kind = "h" /\ \E i \in 1..pos : hs[i] = box
    THEN box
  ELSE BoundAt(kind, pos)

SealAt(t) ==
  /\ box' = t
  /\ leak' = (leak \/ (t > 0 /\ ks[t].x /\ knew))
  /\ leakAll' = (leakAll \/ (t > 0 /\ ks[t].x /\ xRm))
  /\ forged' = (forged \/ t = -1)

Init ==
  /\ ks = <<K(TRUE, FALSE)>> /\ hs = <<1>> /\ rs = <<>>
  /\ xRm = FALSE /\ rmStep = 0 /\ rots = 0
  /\ kind = "g" /\ pos = 0 /\ heldH = 0 /\ heldR = 0 /\ ev = FALSE /\ knew = FALSE
  /\ gks = 0 /\ granted = FALSE /\ box = 0
  /\ leak = FALSE /\ leakAll = FALSE /\ forged = FALSE

Mine == <<ks, hs, rs, xRm, rmStep, rots>>
Gs == <<kind, pos, heldH, heldR, ev, knew, gks>>
Sealed == <<granted, box, leak, leakAll, forged>>

\* an honest admin binds the newest keyset (a writer's rotation) in a step
MStep ==
  /\ hs[Len(hs)] # HN
  /\ hs' = Append(hs, HN)
  /\ rmStep' = IF xRm /\ rmStep = 0 THEN Len(hs) + 1 ELSE rmStep
  /\ UNCHANGED <<ks, rs, xRm, rots>> /\ UNCHANGED Gs /\ UNCHANGED Sealed

\* an honest admin's rotation, with its step
MRot ==
  /\ rots < MaxM /\ hs[Len(hs)] = HN
  /\ ks' = Append(ks, K(~xRm, FALSE)) /\ hs' = Append(hs, Len(ks) + 1)
  /\ rots' = rots + 1
  /\ UNCHANGED <<rs, xRm, rmStep>> /\ UNCHANGED Gs /\ UNCHANGED Sealed

\* a writer's rotation: no step binds it until an admin steps
WRot ==
  /\ rots < MaxM
  /\ ks' = Append(ks, K(~xRm, FALSE)) /\ rots' = rots + 1
  /\ UNCHANGED <<hs, rs, xRm, rmStep>> /\ UNCHANGED Gs /\ UNCHANGED Sealed

RemoveX ==
  /\ ~xRm /\ hs[Len(hs)] = HN
  /\ xRm' = TRUE /\ ks' = Append(ks, K(FALSE, FALSE))
  /\ IF RemoveBy = "admin"
       THEN hs' = Append(hs, Len(ks) + 1) /\ rmStep' = Len(hs) + 1
       ELSE UNCHANGED <<hs, rmStep>>
  /\ UNCHANGED <<rs, rots>> /\ UNCHANGED Gs /\ UNCHANGED Sealed

\* the removed admin signs a step of its branch, binding a keyset it opens
RogueStep ==
  /\ Rogue /\ rmStep > 0 /\ Len(rs) < MaxR
  /\ ks' = Append(ks, K(TRUE, TRUE)) /\ rs' = Append(rs, Len(ks) + 1)
  /\ UNCHANGED <<hs, xRm, rmStep, rots>> /\ UNCHANGED Gs /\ UNCHANGED Sealed

Move(c, l, hH, hR, e) ==
  LET n == Adopt(c, l, hH, hR, e) IN
  /\ kind' = n[1] /\ pos' = n[2]
  /\ knew' = (knew \/ Knows(n[1], n[2]))

\* an honest node answers Head with its path up to step l (it may lag)
DeliverH(l) ==
  /\ kind # "f"
  /\ heldH' = Max(heldH, l)
  /\ Move("h", l, Max(heldH, l), heldR, ev)
  /\ gks' = IF Bind THEN gks ELSE HN
  /\ UNCHANGED <<heldR, ev>> /\ UNCHANGED Mine /\ UNCHANGED Sealed

\* x answers Head with its branch up to step l
DeliverR(l) ==
  /\ kind # "f"
  /\ heldR' = Max(heldR, l)
  /\ Move("r", l, heldH, Max(heldR, l), ev)
  /\ gks' = IF Bind THEN gks ELSE rs[l]
  /\ UNCHANGED <<heldH, ev>> /\ UNCHANGED Mine /\ UNCHANGED Sealed

\* unbound: x answers Head with the honest path and a keyset it opens
DeliverX ==
  /\ ~Bind /\ kind = "h"
  /\ gks' = 1
  /\ UNCHANGED <<kind, pos, heldH, heldR, ev, knew>> /\ UNCHANGED Mine /\ UNCHANGED Sealed

\* the removal's evidence, from a node holding M's role entries
Evidence ==
  /\ rmStep > 0 /\ ~ev /\ kind # "f"
  /\ ev' = TRUE
  /\ IF PathRule = "evid" /\ kind = "r" /\ heldH > J
       THEN kind' = "h" /\ pos' = heldH /\ knew' = (knew \/ Knows("h", heldH))
       ELSE UNCHANGED <<kind, pos, knew>>
  /\ UNCHANGED <<heldH, heldR, gks>> /\ UNCHANGED Mine /\ UNCHANGED Sealed

\* unbound tid: x hands g a stub naming a forged sync ID for M
Forge ==
  /\ ~TidBound /\ kind = "g"
  /\ kind' = "f"
  /\ UNCHANGED <<pos, heldH, heldR, ev, knew, gks>> /\ UNCHANGED Mine /\ UNCHANGED Sealed

Grant ==
  /\ ~granted
  /\ granted' = TRUE
  /\ SealAt(Target)
  /\ UNCHANGED Mine /\ UNCHANGED Gs

\* a rotation or re-seal of A, due once g's target moved
Seal ==
  /\ granted /\ box # Target
  /\ SealAt(Target)
  /\ UNCHANGED granted /\ UNCHANGED Mine /\ UNCHANGED Gs

\* g writes content under A: under an epoch boxing M at Target (a box it
\* judges stale blocks the epoch, so it rotates first)
Write ==
  /\ granted
  /\ SealAt(Target)
  /\ UNCHANGED granted /\ UNCHANGED Mine /\ UNCHANGED Gs

Next ==
  \/ MStep \/ MRot \/ WRot \/ RemoveX \/ RogueStep
  \/ \E l \in 1..Len(hs) : DeliverH(l)
  \/ \E l \in 1..Len(rs) : DeliverR(l)
  \/ DeliverX \/ Evidence \/ Forge \/ Grant \/ Seal \/ Write

Fair ==
  /\ WF_vars(MStep) /\ WF_vars(Grant) /\ WF_vars(Seal) /\ WF_vars(Evidence)
  /\ WF_vars(DeliverH(Len(hs)))

Spec == Init /\ [][Next]_vars /\ Fair

NoLeak == ~leak
NoForged == ~forged
NoLeakAll == ~leakAll
Live == <>[](granted => box = hs[Len(hs)])
=============================================================================
