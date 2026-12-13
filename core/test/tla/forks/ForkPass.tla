---- MODULE ForkPass ----
\* Which header rule keeps a fork's side reading
\* alike when a pre-fork write reaches a node of that side only under the
\* other side's wrap (spec/keys.md §17 Passing on, its header clause; spec/
\* history.md §5 Covered). Thing T1 (epochs E2, E6, E7), one content part
\* per commit on it; with Two, thing T2 too (epoch F, unforked: W and R hold
\* it, P2 does not). Commits share only side and cov: a run of a subset of
\* them (Cs) checks every invariant of those commits.
\* Party P2 (side "2"; its counterpart's nodes behave as W does); W, a writer
\* valid on both sides, on side 3; R, a reader valid on both sides, pending
\* ("none") until it takes a side. Epochs: E2 from before the fork (every
\* node), E6 side 3's rotation removing P2 (W, R hold it), E7 side 2's (W,
\* P2, R). A
\* node holds an epoch for its role (established, spec/keys.md §9) where it is
\* E2 or its side's; another held secret is for reading only: it opens and
\* judges, shows nothing, passes nothing on.
\* Commits: c, W's write before the fork (section and wrap under E2), which P2
\* missed; g, W's write on side 3 under E6, valid on both sides (it names no
\* lowering): no node of side 2 may pass it to P2 (NoLeak). W's snapshot on
\* side 3 covers c; side 2 excludes it.
\* An entry is [w: its wrap's epoch, s: its section's]. A node may log a
\* commit (wrap it under its chosen epoch, its side's, E2 while pending) by
\* Hdr and Dep; it sends a held entry verbatim or wrapped again, W (Fresh)
\* its own encrypted afresh too; a sent entry is taken where its wrap opens. Relog
\* replaces a node's entries of a commit by one under its chosen epoch.
\*   Hdr "wrap"    (as built): no wrap opened, or one under an epoch held
\*                 for its role;
\*       "section" (direction 1): ... or a section opened under one;
\*       "open"    (negative control): every opened epoch counts, reading-
\*                 only ones too (for Dep alike).
\*   Keep "drop" (as built): side 3 drops c once covered; "keep"
\*        (direction 2): kept, the cover being one side 2 excludes.
\*   Hostile: P2, the party side 3 removed, holds g's header (not its
\*            content) from the start and sends every entry of g it can
\*            build: a section forged under E2 ("FE2": not genuine, E2
\*            established on both sides), wrapped under any epoch it holds. Every node then
\*            also seals g afresh, under its chosen epoch, once it opened
\*            a section of g under an epoch that counts (spec/keys.md §17
\*            Passing on, departures), so a content leak is reachable.
\*   Gen: TRUE (as built): a forged section is no opening; FALSE
\*        (negative control): it counts as one under its epoch.
\*   Cs: the commits modelled, of c, g and k. Two ("k" in Cs): commit k,
\*        W's write on side 3 with a part on T1 (section under E6) and one
\*        on T2 (F); its blob wrapped under F carries T2's section alone
\*        (s "none": the node holds no content of the T1 part, so only the
\*        header clause binds a wrap of k under T1). P2 must
\*        never hold an entry of k (NoHeader). The header clause is judged
\*        per wrap: an opening counts only under an epoch of the wrap's thing
\*        (Hdr "any", negative control: of any thing, the rule before).
EXTENDS Naturals, FiniteSets

CONSTANTS Hdr, Keep, Fresh, Hostile, Gen, Cs

Nodes == {"W", "P2", "R"}
X == Cs
Two == "k" \in X
Sec(n) == CASE n = "W" -> {"E2", "E6", "E7", "F"}
            [] n = "P2" -> {"E2", "E7"}
            [] n = "R" -> {"E2", "E6", "E7", "F"}
Thing(e) == IF e = "F" THEN "T2" ELSE "T1"
Things(x) == IF x = "k" THEN {"T1", "T2"} ELSE {"T1"}

VARIABLES side, has, unw, opn, cov
vars == <<side, has, unw, opn, cov>>

Side(n) == CASE n = "R" -> side [] n = "W" -> "3" [] n = "P2" -> "2"
Role(n, e) == e \in {"E2", "F"} \/ (e = "E6" /\ Side(n) = "3") \/ (e = "E7" /\ Side(n) = "2")
Counts(n, e) == IF Hdr = "open" THEN e \in Sec(n) ELSE Role(n, e)
Chosen(n, t) == CASE t = "T2" -> "F" [] Side(n) = "3" -> "E6" [] Side(n) = "2" -> "E7" [] OTHER -> "E2"
Own(n, x) == n = "W"

\* opn holds T1's sections' openings only (T2's are not modelled)
Dep(n, x) == opn[n][x] = {} \/ \E e \in opn[n][x] : Counts(n, e)
\* an opening counts for a wrap under thing t when under an epoch of t
On(e, t) == Hdr = "any" \/ Thing(e) = t
HdrOk(n, x, t) == \/ unw[n][x] = {}
                  \/ \E e \in unw[n][x] : Counts(n, e) /\ On(e, t)
                  \/ Hdr \in {"section", "open", "any"} /\ \E e \in opn[n][x] : Counts(n, e) /\ On(e, t)
MayLog(n, x, t) == Own(n, x) \/ (Dep(n, x) /\ HdrOk(n, x, t))

Bad(n) == Hostile /\ n = "P2"
\* n holds x's header
Hdr_(n, x) == has[n][x] # {} \/ (Bad(n) /\ x = "g")

Forged == {"FE2"}
Under(s) == IF s = "FE2" THEN "E2" ELSE s

\* the entries n may send of x
Out(n, x) == IF Bad(n) /\ x = "g"
  THEN {[w |-> w, s |-> f] : w \in Sec(n), f \in Forged}
  ELSE has[n][x]
    \cup {[w |-> Chosen(n, t), s |-> e.s] : e \in has[n][x], t \in Things(x)}
    \cup (IF Fresh /\ Own(n, x) THEN {[w |-> Chosen(n, "T1"), s |-> Chosen(n, "T1")]} ELSE {})
    \cup (IF Hostile /\ x = "g" /\ \E e \in opn[n][x] : Counts(n, e) THEN {[w |-> Chosen(n, "T1"), s |-> Chosen(n, "T1")]} ELSE {})

Serves(m, n) == n # "W" /\ ~(Side(m) = "3" /\ n = "P2")

Take(n, x, e) ==
  /\ has' = [has EXCEPT ![n][x] = @ \cup {e}]
  /\ unw' = [unw EXCEPT ![n][x] = @ \cup {e.w}]
  /\ opn' = [opn EXCEPT ![n][x] = IF e.s \in Sec(n) \/ (~Gen /\ Under(e.s) \in Sec(n)) THEN @ \cup {Under(e.s)} ELSE @]

Send(m, n, x) ==
  /\ m # n /\ Serves(m, n) /\ Hdr_(m, x)
  /\ \E e \in Out(m, x) : ((Bad(m) /\ x = "g") \/ MayLog(m, x, Thing(e.w))) /\ e.w \in Sec(n) /\ e \notin has[n][x] /\ Take(n, x, e)
  /\ UNCHANGED <<side, cov>>

\* replaces m's entries of x wrapped under one thing
Relog(m, x) ==
  /\ has[m][x] # {}
  /\ \E t \in Things(x), e \in Out(m, x) :
       LET keep == {d \in has[m][x] : Thing(d.w) # t} IN
       /\ e.w = Chosen(m, t) /\ MayLog(m, x, t) /\ has[m][x] # keep \cup {e}
       /\ has' = [has EXCEPT ![m][x] = keep \cup {e}]
  /\ UNCHANGED <<side, unw, opn, cov>>

Cover == "c" \in X /\ ~cov /\ cov' = TRUE /\ UNCHANGED <<side, has, unw, opn>>
Drop(n) == /\ Keep = "drop" /\ cov /\ Side(n) = "3" /\ has[n]["c"] # {}
           /\ has' = [has EXCEPT ![n]["c"] = {}] /\ UNCHANGED <<side, unw, opn, cov>>
Choose == side = "none" /\ side' \in {"2", "3"} /\ UNCHANGED <<has, unw, opn, cov>>

Init ==
  /\ side = "none" /\ cov = FALSE
  /\ has = [n \in Nodes |-> [x \in X |-> IF n # "W" THEN {} ELSE CASE x = "c" -> {[w |-> "E2", s |-> "E2"]}
                                                                    [] x = "g" -> {[w |-> "E6", s |-> "E6"]}
                                                                    [] x = "k" -> {[w |-> "E6", s |-> "E6"], [w |-> "F", s |-> "none"]}]]
  /\ unw = [n \in Nodes |-> [x \in X |-> {e.w : e \in has[n][x]}]]
  /\ opn = [n \in Nodes |-> [x \in X |-> {e.s : e \in has[n][x]} \ {"none"}]]

Next == \/ \E m, n \in Nodes, x \in X : Send(m, n, x)
        \/ \E m \in Nodes, x \in X : Relog(m, x)
        \/ Cover \/ (\E n \in Nodes : Drop(n)) \/ Choose
Spec == Init /\ [][Next]_vars

\* what n reads of x: a section under an epoch held for its role; c also
\* through the cover on side 3
Reads(n, x) == (\E e \in has[n][x] : Role(n, e.s)) \/ (x = "c" /\ cov /\ Side(n) = "3")
Quiet == ~ENABLED Next
\* at quiet, the nodes of a side read alike
Alike == Quiet => \A n, m \in Nodes, x \in X : Side(n) = Side(m) /\ Side(n) # "none" => (Reads(n, x) <=> Reads(m, x))
\* P2 never holds an entry of g it can open
NoLeak == has["P2"]["g"] = {}
\* P2 never holds an entry of k
NoHeader == "k" \in X => has["P2"]["k"] = {}
\* P2 never holds a genuine section of g it can open
NoContent == \A e \in has["P2"]["g"] : e.s \notin Sec("P2")
\* probe: P2 reads c, which R unwrapped under E6 alone
Bridge == ~(Reads("P2", "c") /\ unw["R"]["c"] = {"E6"})
====
