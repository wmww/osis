---- MODULE Routes ----
\* The routes rule (notes/convergence-design.md, Routes): a holder H learns every write that
\* ends or decides its grant or credential.
\* Served (built): an ended open is served the rotations superseding its epoch e and the
\* certificate blobs at the sync epochs they supersede, judged per entry from what each is now;
\* served out, it closes, and its credential stays spent while what it is served is what it was
\* at the close (spec/sync-opens.md §6), else it opens again.
\* Readable ends: a role commit E on the unit's thing T whose body lies under an epoch H lacks
\* reaches H as a certificate copy C of E's walk's cut on T at E's certificate epoch (the least
\* epoch a held commit giving sync epochs whose evidence holds E is wrapped under). J, the
\* commit giving H its grant, is such a commit (E writes J's grant or a grant of its path) and H
\* opened J, so H holds that epoch. N logs C once it holds E and J, and keeps J while it holds
\* an E dropping J.
\* Faces (N receives the writes in any order and serves H what H opens of them):
\*   "loser": R, a rotation superseding e that leaves H out (its writer never held J), wrapped
\*     under e; E, a write dropping J by its frontier (a single-use link's finalization), under
\*     R's epoch; J reaches N only as H logs it (at most twice) and gives nothing once E is held.
\*   "winner": R boxes H at R's epoch, which H takes only once its grant stands; E, under R's
\*     epoch, makes J stand (it drops the write that voided J).
\*   "alone": E, a removal of H that went alone, logged only under R's epoch (R by a node that
\*     knew E, leaving H out); J is E's evidence.
\*   "grows": X, a rotation superseding e whose body N holds before it can judge it one.
\* CopyAt "cert": C at E's certificate epoch. "newest": at the newest epoch boxed to J's holder
\*   (R's in the winner face, which H opens only once it learns E). "none": no copy (today: on
\*   T, E's body is its only entry).
\* Serve "now": an entry is served by what it is now; "logged": only if judged so when logged.
\* KeepEnded: N keeps J while it holds E (FALSE: J goes once E is held, and C, whose
\*   certificate epoch rests on J, with it).
\* SpentKey "served": a spent credential stands while what N serves the open is what it was at
\*   the close; "rotations": while the rotations superseding e (and the epochs they supersede)
\*   are, which a copy logged later does not move.
EXTENDS Naturals, FiniteSets

CONSTANTS Face, Serve, CopyAt, KeepEnded, SpentKey

Writes == IF Face = "grows" THEN {"X"} ELSE {"R", "E", "J"}
Decides == CASE Face = "grows"  -> {"X"}
             [] Face = "winner" -> {"E"}
             [] OTHER           -> {"R", "E"}
Rot == {"R", "X"}                \* rotations superseding e
\* What H opens: R and X under e; C at E's certificate epoch, or at the newest epoch boxed to
\* J's holder unless H takes that one only after E.
Opens == Rot \cup (IF CopyAt = "cert" \/ (CopyAt = "newest" /\ Face # "winner") THEN {"C"} ELSE {})

VARIABLES nheld, judged, atlog, hheld, open, spent, jlogs
vars == <<nheld, judged, atlog, hheld, open, spent, jlogs>>

\* What N serves H now: the rotations superseding e and the certificate blobs at the epochs
\* they supersede (C), of those H opens.
Served ==
  LET j == nheld \cap judged \cap Opens \cap (Rot \cup {"C"}) IN
  IF Serve = "now" THEN j ELSE j \cap atlog

Key == IF SpentKey = "served" THEN Served ELSE nheld \cap judged \cap Rot

\* What H learns from what it holds: C gives E.
Learned == hheld \cup (IF "C" \in hheld THEN {"E"} ELSE {})

Init ==
  /\ nheld = {}
  /\ judged = (Writes \ {"X"}) \cup {"C"}
  /\ atlog = {}
  /\ hheld = {}
  /\ open = "ended"
  /\ spent = {}
  /\ jlogs = 0

\* N receives and logs w (J at most twice: H logs it, then logs it again once).
Arrive(w) ==
  /\ w \in Writes \ nheld
  /\ w = "J" => jlogs < 2
  /\ nheld' = nheld \cup {w}
  /\ atlog' = atlog \cup ({w} \cap judged)
  /\ jlogs' = IF w = "J" THEN jlogs + 1 ELSE jlogs
  /\ UNCHANGED <<judged, hheld, open, spent>>

\* N logs C: it holds E and J.
MakeCopy ==
  /\ CopyAt # "none"
  /\ {"E", "J"} \subseteq nheld
  /\ "C" \notin nheld
  /\ nheld' = nheld \cup {"C"}
  /\ atlog' = atlog \cup {"C"}
  /\ UNCHANGED <<judged, hheld, open, spent, jlogs>>

\* The loser's J gives nothing once E is held; without KeepEnded it goes, and C with it.
DropJ ==
  /\ Face = "loser"
  /\ ~KeepEnded
  /\ {"E", "J"} \subseteq nheld
  /\ nheld' = nheld \ {"J", "C"}
  /\ UNCHANGED <<judged, atlog, hheld, open, spent, jlogs>>

\* N comes to judge X a rotation superseding e.
Learn ==
  /\ Face = "grows"
  /\ "X" \notin judged
  /\ judged' = judged \cup {"X"}
  /\ UNCHANGED <<nheld, atlog, hheld, open, spent, jlogs>>

ServeOne(w) ==
  /\ open = "ended"
  /\ w \in Served \ hheld
  /\ hheld' = hheld \cup {w}
  /\ UNCHANGED <<nheld, judged, atlog, open, spent, jlogs>>

Close ==
  /\ open = "ended"
  /\ Served \subseteq hheld
  /\ open' = "closed"
  /\ spent' = Key
  /\ UNCHANGED <<nheld, judged, atlog, hheld, jlogs>>

Reopen ==
  /\ open = "closed"
  /\ Key # spent
  /\ open' = "ended"
  /\ UNCHANGED <<nheld, judged, atlog, hheld, spent, jlogs>>

Next ==
  \/ \E w \in Writes \cup {"C"} : Arrive(w) \/ ServeOne(w)
  \/ MakeCopy \/ DropJ \/ Learn \/ Close \/ Reopen

Spec == Init /\ [][Next]_vars
        /\ \A w \in Writes \cup {"C"} : WF_vars(Arrive(w)) /\ WF_vars(ServeOne(w))
        /\ WF_vars(MakeCopy) /\ WF_vars(Learn) /\ WF_vars(Close)
        /\ WF_vars(Reopen)

\* H comes to hold every write deciding its grant or credential, or a copy of it it opens.
Told == <>[](Decides \subseteq Learned)
====
