---- MODULE Routes ----
\* The routes rule (notes/convergence-design.md, Rules 3): any write ending a
\* holder's grant or credential is served to that holder under a credential it
\* holds, judged per entry from what each entry is now, never from when it was
\* logged. Holder H, ended at node N (its credential's epoch e superseded or
\* its grant ended); N receives the writes below in any order and serves H
\* while H's open is ended; served out, the open closes and its credential
\* stays spent while what decides its ending entries is what it was at the
\* close (spec/sync-opens.md §6 Served out), else it opens again.
\*   Face "frontier": R, a rotation superseding e that does not end H's grant
\*     (it boxes others), and F, a write dropping H's grant by its frontier
\*     (a finalization flipping a link race), no rotation (issues/
\*     ended-holder-untold.md, A single-use link race's loser).
\*   Face "derived": D, a rotation of the mint admin a derived epoch of S
\*     derives from: no entry of S's units by today's rules.
\*   Face "grows": X, a rotation superseding e whose body N holds before it
\*     can judge it one (Xc: what makes it judgeable, a fork's rotation held
\*     later): an entry logged while no ending entry.
\* Serve "any": the rule (every write ending H's grant or credential that N
\*   judges so, readable by H). "rotations": today's ending entries
\*   (rotations of S's thing superseding e). "logged": the rule, but an entry
\*   counts as ending only if judged one when logged.
\* SpentKey "ending": a spent credential stands while N's ending entries for
\*   it are those at the close; "rotations": while the rotations superseding
\*   e are (today's wording).
EXTENDS FiniteSets

CONSTANTS Face, Serve, SpentKey

Writes == CASE Face = "frontier" -> {"R", "F"}
            [] Face = "derived"  -> {"D"}
            [] OTHER             -> {"X"}
Ends == Writes                    \* each ends H's grant or credential
Rot == {"R", "X"}                 \* rotations of S's thing superseding e

VARIABLES nheld, judged, atlog, hheld, open, spent
vars == <<nheld, judged, atlog, hheld, open, spent>>

\* What N serves H as ending entries now.
Ending ==
  LET j == nheld \cap judged IN
  CASE Serve = "any"       -> j \cap Ends
    [] Serve = "rotations" -> j \cap Rot
    [] OTHER               -> j \cap atlog \cap Ends

\* What a spent credential stands on.
Key == IF SpentKey = "ending" THEN Ending ELSE nheld \cap judged \cap Rot

Init ==
  /\ nheld = {}
  /\ judged = Writes \ {"X"}
  /\ atlog = {}
  /\ hheld = {}
  /\ open = "ended"
  /\ spent = {}

\* N receives and logs w.
Arrive(w) ==
  /\ w \in Writes \ nheld
  /\ nheld' = nheld \cup {w}
  /\ atlog' = atlog \cup ({w} \cap judged)
  /\ UNCHANGED <<judged, hheld, open, spent>>

\* N comes to judge X a rotation superseding e.
Learn ==
  /\ Face = "grows"
  /\ "X" \notin judged
  /\ judged' = judged \cup {"X"}
  /\ UNCHANGED <<nheld, atlog, hheld, open, spent>>

ServeOne(w) ==
  /\ open = "ended"
  /\ w \in Ending \ hheld
  /\ hheld' = hheld \cup {w}
  /\ UNCHANGED <<nheld, judged, atlog, open, spent>>

Close ==
  /\ open = "ended"
  /\ Ending \subseteq hheld
  /\ open' = "closed"
  /\ spent' = Key
  /\ UNCHANGED <<nheld, judged, atlog, hheld>>

Reopen ==
  /\ open = "closed"
  /\ Key # spent
  /\ open' = "ended"
  /\ UNCHANGED <<nheld, judged, atlog, hheld, spent>>

Next ==
  \/ \E w \in Writes : Arrive(w) \/ ServeOne(w)
  \/ Learn \/ Close \/ Reopen

Spec == Init /\ [][Next]_vars
        /\ \A w \in Writes : WF_vars(Arrive(w)) /\ WF_vars(ServeOne(w))
        /\ WF_vars(Learn) /\ WF_vars(Close) /\ WF_vars(Reopen)

\* H comes to hold every write ending its grant or credential.
Told == <>[](Ends \subseteq hheld)
====
