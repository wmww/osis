---- MODULE KeyRot ----
\* issues/simple-keys-build.md (Rotation): one read key per thing, sealed to the current keys of
\* each actor that reads it; an actor's KEM key derives from its read key.
\* World (below): things, `Reads` the pairs <<m, x>> (actor m holds read on x), one or two writer
\*   nodes per thing. P holds read on PT by a grant of its own and is removed once: by an admin (the
\*   removal and PT's rotation one commit) or by itself (no rotation; PT's writers hear later).
\*   Nodes sync pairwise; P is served every box ever made (the worst case).
\* A key record: its thing, the keys it supersedes, whether it boxes P, and per reading actor one
\*   box naming the actor keys it is sealed to (more than one: jointly, all needed to open).
\* A rotation is due at a writer of x holding: P's removal with a current key of x whose base does
\*   not reach it; a current key of x with a box naming an actor key the node holds superseded; or a
\*   current key of x it cannot open (Strand "excl": unless the key leaves out, as "leads back"
\*   still asks, every actor the node would open it through; "plain": whatever the reason;
\*   "pair": as "excl", and see Rot).
\* Closed FALSE: role commits pass without what their basis names.
\* Rule "naive": a rotation seals each actor at its current keys. "reach": but leaves out an actor
\*   whose current keys lead back, through boxes, to a key of x being superseded, and any writer
\*   seals it in once they no longer do. "reach1": that, looking one box deep only.
\* Joint FALSE: sealed to one current key of the actor. Eager FALSE: a due rotation of an actor
\*   waits for a write that never comes. Spur: rotations made for another reason, by a node that
\*   may not hold the removal.
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS World, Rule, Joint, Eager, Removal, MaxK, Spur, Closed, Strand
VARIABLES ks, kn, knowsR, removed, spur
vars == <<ks, kn, knowsR, removed, spur>>

\* "chain": P on Team, Team reads Company, Company reads A. "conc": P on M (two writers), M reads A.
\* "cycle": X and Y read each other, P on Y. "cycle3": Y reads Z, Z reads X, X reads Y, P on Y.
Ord == CASE World = "chain" -> <<"T", "C", "A">> [] World = "conc" -> <<"M", "A">>
         [] World \in {"cycle", "ringw"} -> <<"X", "Y">> [] OTHER -> <<"X", "Y", "Z">>
Reads == CASE World = "chain" -> {<<"T", "C">>, <<"C", "A">>} [] World = "conc" -> {<<"M", "A">>}
           [] World \in {"cycle", "ringw"} -> {<<"X", "Y">>, <<"Y", "X">>}
           [] OTHER -> {<<"X", "Y">>, <<"Z", "X">>, <<"Y", "Z">>}
Writers == CASE World = "chain" -> [T |-> {"wt"}, C |-> {"wc"}, A |-> {"wa"}]
             [] World = "conc" -> [M |-> {"w1", "w2"}, A |-> {"wa"}]
             [] World = "cycle" -> [X |-> {"wx"}, Y |-> {"wy"}]
             [] World = "ringw" -> [X |-> {"w1", "w2"}, Y |-> {"w1", "w2"}]
             [] OTHER -> [X |-> {"wx"}, Y |-> {"wy"}, Z |-> {"wz"}]
PT == CASE World = "chain" -> "T" [] World = "conc" -> "M" [] OTHER -> "Y"
\* "ringw": the ring, X written only by Y's two members, who hold nothing on X themselves.
Direct(x) == IF World = "ringw" /\ x = "X" THEN {} ELSE Writers[x]
Things == {Ord[i] : i \in 1..Len(Ord)}
Nodes == UNION {Writers[x] : x \in Things}
Actors == {r[1] : r \in Reads}
Readers(x) == {r[1] : r \in {q \in Reads : q[2] = x}}
Ids == 1..Len(ks)
Of(K, x) == {k \in K : ks[k].t = x}
Cur(w, x) == {k \in Of(kn[w], x) : \A j \in kn[w] : k \notin ks[j].sup}
Old(w) == {k \in kn[w] : \E j \in kn[w] : k \in ks[j].sup}
Named(k) == UNION {b[2] : b \in ks[k].box}
RECURSIVE ReachN(_, _, _)
ReachN(w, K, n) == IF n = 0 THEN K ELSE ReachN(w, K \cup UNION {Named(k) : k \in K \cap kn[w]}, n - 1)
Reach(w, K) == ReachN(w, K, IF Rule = "reach1" THEN 1 ELSE Len(ks))
\* actor m's current keys at w lead back to a key of x in `gone`
Back(w, m, gone) == Rule # "naive" /\ Reach(w, Cur(w, m)) \cap gone # {}
RECURSIVE OpenN(_, _)
OpenN(K, n) == IF n = 0 THEN K ELSE
  OpenN(K \cup {k \in Ids : \E b \in ks[k].box : b[2] # {} /\ b[2] \subseteq K}, n - 1)
POpen == OpenN({k \in Ids : ks[k].boxP}, Len(ks))

\* w opens key k: its own, one boxing it, or by a box to an actor it is a member of
CanOpen(w, k) == ks[k].mk = w \/ w \in Direct(ks[k].t) \/ \E b \in ks[k].box : w \in Direct(b[1])
\* k leaves out, as the rule still asks at w, every actor w could open it through
OutByRule(w, x, k) == \A m \in Readers(x) : w \in Direct(m) =>
  (\A b \in ks[k].box : b[1] # m) /\ Back(w, m, Of(Old(w), x))
Due(w, x) ==
  \/ x = PT /\ knowsR[w] /\ \E k \in Cur(w, x) : ~ks[k].knew
  \/ \E k \in Cur(w, x) : Named(k) \cap Old(w) # {}
  \/ \E k \in Cur(w, x) : ~CanOpen(w, k) /\ ~(Strand # "plain" /\ OutByRule(w, x, k))
\* w rotates x, holding P's removal or not (kr). Strand "pair": where it leaves out an actor m it
\* reaches x through (so it writes m), it rotates m next and seals each to the other's new key.
Rec(w, x, kr, box) == [t |-> x, sup |-> Cur(w, x), boxP |-> (x = PT /\ ~kr), box |-> box,
                       knew |-> (x = PT /\ kr), mk |-> w,
                       safe |-> ((x = PT /\ kr) \/ \E m \in Readers(x) : \E k \in Cur(w, m) : ks[k].safe)]
Rot(w, x, kr) ==
  /\ Cardinality(Of(Ids, x)) < MaxK
  /\ LET ms == {m \in Readers(x) : ~Back(w, m, Of(kn[w], x))}
         outs == IF Strand = "pair" THEN {m \in Readers(x) \ ms : w \in Direct(m) /\ w \in Writers[m]} ELSE {}
         n == Len(ks) IN
     \E f \in [ms -> SUBSET Ids] :
       /\ \A m \in ms : IF Joint THEN f[m] = Cur(w, m) ELSE f[m] \subseteq Cur(w, m) /\ Cardinality(f[m]) = 1
       /\ IF outs = {} THEN
            /\ ks' = Append(ks, Rec(w, x, kr, {<<m, f[m]>> : m \in ms}))
            /\ kn' = [kn EXCEPT ![w] = @ \cup {n + 1}]
          ELSE LET m == CHOOSE m \in outs : TRUE
                   rs == {r \in Readers(m) \ {x} : ~Back(w, r, Of(kn[w], m))} IN
            /\ Cardinality(Of(Ids, m)) < MaxK
            /\ ks' = ks \o <<Rec(w, x, kr, {<<q, f[q]>> : q \in ms} \cup {<<m, {n + 2}>>}),
                              Rec(w, m, knowsR[w], {<<x, {n + 1}>>} \cup {<<r, Cur(w, r)>> : r \in rs})>>
            /\ kn' = [kn EXCEPT ![w] = @ \cup {n + 1, n + 2}]
Rotate(w, x) ==
  /\ w \in Writers[x] /\ Due(w, x) /\ (Eager \/ x \notin Actors)
  /\ Rot(w, x, knowsR[w]) /\ UNCHANGED <<knowsR, removed, spur>>
Spurious(w, x) ==
  /\ w \in Writers[x] /\ spur < Spur /\ spur' = spur + 1
  /\ Rot(w, x, knowsR[w]) /\ UNCHANGED <<knowsR, removed>>
\* a writer seals in an actor a current key leaves out
CanReseal(w, x, m, k) ==
  /\ w \in Writers[x] /\ k \in Cur(w, x) /\ CanOpen(w, k) /\ m \in Readers(x) /\ \A b \in ks[k].box : b[1] # m
  /\ Cur(w, m) # {} /\ ~Back(w, m, Of(Old(w), x))
Reseal(w, x, m, k) ==
  /\ CanReseal(w, x, m, k)
  /\ ks' = [ks EXCEPT ![k].box = @ \cup {<<m, Cur(w, m)>>}]
  /\ UNCHANGED <<kn, knowsR, removed, spur>>
Remove(w) ==
  /\ ~removed /\ removed' = TRUE /\ w \in Writers[PT]
  /\ IF Removal = "admin" THEN knowsR' = [knowsR EXCEPT ![w] = TRUE] /\ Rot(w, PT, TRUE)
     ELSE UNCHANGED <<ks, kn, knowsR>>
  /\ UNCHANGED spur
Hear(w) == /\ removed /\ w \in Writers[PT] /\ ~knowsR[w] /\ knowsR' = [knowsR EXCEPT ![w] = TRUE]
           /\ UNCHANGED <<ks, kn, removed, spur>>
Sync(a, b) ==
  /\ a # b
  /\ LET K == kn[a] \cup kn[b]
         \* a role commit comes with what its basis names: a key made holding the removal brings it
         r(n) == knowsR[n] \/ (Closed /\ n \in Writers[PT] /\ \E k \in Of(K, PT) : ks[k].knew) IN
     /\ (kn[a] # K \/ kn[b] # K \/ r(a) # knowsR[a] \/ r(b) # knowsR[b])
     /\ kn' = [kn EXCEPT ![a] = K, ![b] = K]
     /\ knowsR' = [knowsR EXCEPT ![a] = r(a), ![b] = r(b)]
  /\ UNCHANGED <<ks, removed, spur>>

Idx(x) == CHOOSE i \in 1..Len(Ord) : Ord[i] = x
Init == /\ ks = [i \in 1..Len(Ord) |-> [t |-> Ord[i], sup |-> {}, boxP |-> (Ord[i] = PT),
                   box |-> {<<m, {Idx(m)}>> : m \in Readers(Ord[i])}, knew |-> FALSE, mk |-> "-", safe |-> FALSE]]
        /\ kn = [w \in Nodes |-> 1..Len(Ord)] /\ knowsR = [w \in Nodes |-> FALSE]
        /\ removed = FALSE /\ spur = 0
Next == \/ \E w \in Nodes, x \in Things : Rotate(w, x) \/ Spurious(w, x)
        \/ \E w \in Nodes, x \in Things, m \in Things, k \in Ids : Reseal(w, x, m, k)
        \/ \E w \in Nodes : Remove(w) \/ Hear(w)
        \/ \E a, b \in Nodes : Sync(a, b)
Spec == Init /\ [][Next]_vars

Rest == /\ removed /\ \A a, b \in Nodes : kn[a] = kn[b]
        /\ \A w \in Writers[PT] : knowsR[w]
        /\ \A w \in Nodes, x \in Things : w \in Writers[x] =>
             /\ ~(Due(w, x) /\ (Eager \/ x \notin Actors))
             /\ \A m \in Things, k \in Ids : ~CanReseal(w, x, m, k)
\* at rest P opens no current key
Excluded == Rest => \A w \in Nodes, x \in Things : Cur(w, x) \cap POpen = {}
\* at rest every reading actor is sealed in at every current key
BothWays == Rest => \A r \in Reads, w \in Nodes : \A k \in Cur(w, r[2]) : \E b \in ks[k].box : b[1] = r[1]
\* P opens no key whose rotator held the removal, or a key of an actor made holding it
NoRegress == \A k \in Ids : ks[k].safe => k \notin POpen
\* no thing is rotated up to the bound
\* no rotation supersedes a key of PT made holding the removal without holding it itself
NoUndo == \A k \in Of(Ids, PT) : ~ks[k].knew => \A j \in ks[k].sup : ~ks[j].knew
Bounded == \A x \in Things : Cardinality(Of(Ids, x)) < MaxK
Probe == ~Rest
====
