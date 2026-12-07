---- MODULE Routes ----
\* The routes rule (notes/convergence-design.md, Rules 3): any write ending a
\* holder's grant or credential is served to that holder, judged per entry
\* from what each entry is now, never from when it was logged; and a holder
\* opens every write ending its grant (readable ends): where such a write's
\* body opens only under an epoch the holder lacks, a node holding the write
\* and the ended grant write logs the write's walk cut as a certificate copy
\* at the newest epoch the holder holds, and keeps the ended grant write's
\* role parts while it holds the write ending it.
\* Holder H, ended at node N (its credential's epoch e superseded or its
\* grant ended); N receives the writes below in any order and serves H what
\* H opens of them while H's open is ended; served out, the open closes and
\* its credential stays spent while what decides its ending entries is what
\* it was at the close (spec/sync-opens.md §6 Served out), else it opens
\* again.
\*   Face "frontier": R, a rotation superseding e that leaves H out (its
\*     writer never held H's grant), F, a write dropping H's grant by its
\*     frontier (a finalization flipping a link race), no rotation, wrapped
\*     under R's epoch, which H lacks; J, the grant write giving H its grant
\*     at e (H logged it; it reaches N as any shown entry, at most twice:
\*     logged, then logged again once). C: F's copy at e.
\*   Face "alone": R, a rotation superseding e by a node that never held the
\*     removal; A, a removal of H that went alone (its author could not
\*     rotate), wrapped under e.
\*   Face "derived": D, a rotation of the mint admin a derived epoch of S
\*     derives from: no entry of S's units by today's rules.
\*   Face "grows": X, a rotation superseding e whose body N holds before it
\*     can judge it one (Learn: what makes it judgeable, a fork's rotation
\*     held later): an entry logged while no ending entry.
\* Serve "any": the rule (every write ending H's grant or credential that N
\*   judges so, and every copy of one). "rotations": today's ending entries
\*   (rotations of S's thing superseding e). "logged": the rule, but an entry
\*   counts as ending only if judged one when logged.
\* Copy: N logs C. KeepEnded: N keeps J while it holds F (FALSE: J gives
\*   nothing once F is held and goes, and C, resting on it, goes with it).
\* SpentKey "ending": a spent credential stands while N's ending entries for
\*   it are those at the close; "rotations": while the rotations superseding
\*   e are (today's wording).
EXTENDS Naturals, FiniteSets

CONSTANTS Face, Serve, SpentKey, Copy, KeepEnded

Writes == CASE Face = "frontier" -> {"R", "F", "J"}
            [] Face = "alone"    -> {"R", "A"}
            [] Face = "derived"  -> {"D"}
            [] OTHER             -> {"X"}
Ends == Writes \ {"J"}            \* each ends H's grant or credential
Rot == {"R", "X"}                 \* rotations of S's thing superseding e
Opens == {"R", "A", "D", "X", "C"} \* what H opens: F lies under R's epoch
CopyOf == [c \in {"C"} |-> "F"]

VARIABLES nheld, judged, atlog, hheld, open, spent, jlogs
vars == <<nheld, judged, atlog, hheld, open, spent, jlogs>>

\* What N serves H as ending entries now.
Ending ==
  LET j == nheld \cap judged \cap Opens IN
  CASE Serve = "any"       -> j \cap (Ends \cup {"C"})
    [] Serve = "rotations" -> j \cap Rot
    [] OTHER               -> j \cap atlog \cap (Ends \cup {"C"})

\* What a spent credential stands on.
Key == IF SpentKey = "ending" THEN Ending ELSE nheld \cap judged \cap Rot

\* What H learns from what it holds: a copy gives its write.
Learned == hheld \cup {CopyOf[c] : c \in hheld \cap {"C"}}

Init ==
  /\ nheld = {}
  /\ judged = (Writes \ {"X"}) \cup {"C"}
  /\ atlog = {}
  /\ hheld = {}
  /\ open = "ended"
  /\ spent = {}
  /\ jlogs = 0

\* N receives and logs w (J only as H logs it: at most twice).
Arrive(w) ==
  /\ w \in Writes \ nheld
  /\ w = "J" => jlogs < 2
  /\ nheld' = nheld \cup {w}
  /\ atlog' = atlog \cup ({w} \cap judged)
  /\ jlogs' = IF w = "J" THEN jlogs + 1 ELSE jlogs
  /\ UNCHANGED <<judged, hheld, open, spent>>

\* N logs F's copy at e: it holds F and the grant write F ends.
MakeCopy ==
  /\ Copy
  /\ {"F", "J"} \subseteq nheld
  /\ "C" \notin nheld
  /\ nheld' = nheld \cup {"C"}
  /\ atlog' = atlog \cup {"C"}
  /\ UNCHANGED <<judged, hheld, open, spent, jlogs>>

\* J gives nothing once F is held; without KeepEnded it goes, and C with it.
DropJ ==
  /\ ~KeepEnded
  /\ {"F", "J"} \subseteq nheld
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
  /\ w \in Ending \ hheld
  /\ hheld' = hheld \cup {w}
  /\ UNCHANGED <<nheld, judged, atlog, open, spent, jlogs>>

Close ==
  /\ open = "ended"
  /\ Ending \subseteq hheld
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

\* H comes to hold every write ending its grant or credential, or a copy of
\* it that it opens.
Told == <>[](Ends \subseteq Learned)
====
