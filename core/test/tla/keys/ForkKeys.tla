---- MODULE ForkKeys ----
\* issues/simple-keys-build.md (Forks): one read key of thing T through a fork. Admins A and B each
\* remove the other (rA removes B, rB removes A), each removal carrying its rotation. C writes T
\* and is removed by nobody. The fork ends when B leaves on its own side too (eB): rB is then void.
\* A node's reading: the removals it holds applied. A and B read their own; C, holding both, takes
\*   a side, switches, or holds T pending (no read, write or rotation).
\* A key record: what it supersedes, whom it boxes, its base (the removals its commit's basis
\*   reaches, those applied at its writer) and its history (earlier keys, opened with it).
\* Counts "base": a key record counts at a node (is current, supersedes) only where every removal
\*   of its base is applied; "any": wherever its writer's path holds (C's everywhere).
\* Due: a current key whose base misses a removal applied at the node, or that the node cannot open.
\* Carry (what a history may hold): "side": a key whose base, less removals void for good, lies in
\*   the new key's base; "all": any key its writer opens; "counts": only keys that count there.
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Counts, Carry, MaxK, MaxWr
VARIABLES ks, kn, knows, side, wr
vars == <<ks, kn, knows, side, wr>>

Parties == {"A", "B", "C"}
Ids == 1..Len(ks)
Gone(R) == (IF "rA" \in R THEN {"B"} ELSE {}) \cup (IF "rB" \in R THEN {"A"} ELSE {})
Void(n) == IF "eB" \in knows[n] THEN {"rB"} ELSE {}
\* the removals n holds applied
Reading(n) ==
  IF "eB" \in knows[n] THEN knows[n] \cap {"rA"}
  ELSE IF n = "A" THEN knows[n] \cap {"rA"} ELSE IF n = "B" THEN knows[n] \cap {"rB"}
  ELSE IF {"rA", "rB"} \subseteq knows[n] THEN (IF side = "A" THEN {"rA"} ELSE {"rB"})
  ELSE knows[n] \cap {"rA", "rB"}
Pending(n) == n = "C" /\ side = "P" /\ {"rA", "rB"} \subseteq knows[n] /\ "eB" \notin knows[n]
Count(k, n) == Counts = "any" \/ ks[k].base \subseteq Reading(n)
Cur(n) == {k \in kn[n] : Count(k, n) /\ \A j \in kn[n] : Count(j, n) => k \notin ks[j].sup}
RECURSIVE OpenN(_, _, _)
OpenN(p, K, n) == IF n = 0 THEN K ELSE OpenN(p, K \cup UNION {ks[k].hist : k \in K}, n - 1)
Opens(p) == OpenN(p, {k \in Ids : p \in ks[k].box}, Len(ks))
Due(n) == \E k \in Cur(n) : ~(Reading(n) \subseteq ks[k].base) \/ k \notin Opens(n)
CarryOk(n, j, base) ==
  CASE Carry = "all" -> TRUE
    [] Carry = "counts" -> ks[j].base \subseteq base
    [] OTHER -> (ks[j].base \ Void(n)) \subseteq base
NewKey(n, R) == [sup |-> Cur(n), box |-> Parties \ Gone(R), base |-> R,
                 hist |-> {j \in Opens(n) \cap kn[n] : CarryOk(n, j, R)}]
Rot(n, R) == /\ Len(ks) < MaxK /\ ks' = Append(ks, NewKey(n, R))
             /\ kn' = [kn EXCEPT ![n] = @ \cup {Len(ks) + 1}]
Remove(a) ==
  LET r == IF a = "A" THEN "rA" ELSE "rB" IN
  /\ a \in {"A", "B"} /\ \A n \in Parties : r \notin knows[n] /\ "eB" \notin knows[a]
  /\ knows' = [knows EXCEPT ![a] = @ \cup {r}]
  /\ Rot(a, {r}) /\ UNCHANGED <<side, wr>>
End == /\ {"rA", "rB"} \subseteq knows["B"] /\ "eB" \notin knows["B"]
       /\ knows' = [knows EXCEPT !["B"] = @ \cup {"eB"}] /\ UNCHANGED <<ks, kn, side, wr>>
Rotate(n) == /\ ~Pending(n) /\ Due(n) /\ n \notin Gone(Reading(n))
             /\ Rot(n, Reading(n)) /\ UNCHANGED <<knows, side, wr>>
HistAdd(n, k, j) ==
  /\ ~Pending(n) /\ k \in Cur(n) /\ {k, j} \subseteq Opens(n) \cap kn[n] /\ j \notin ks[k].hist /\ j # k
  /\ (\E w \in wr : w.key = j) /\ CarryOk(n, j, ks[k].base)
  /\ ks' = [ks EXCEPT ![k].hist = @ \cup {j}] /\ UNCHANGED <<kn, knows, side, wr>>
Write(n) ==
  /\ ~Pending(n) /\ ~Due(n) /\ n \notin Gone(Reading(n)) /\ Cardinality(wr) < MaxWr
  /\ \E k \in Cur(n) : wr' = wr \cup {[key |-> k, rd |-> Reading(n), by |-> n]}
  /\ UNCHANGED <<ks, kn, knows, side>>
Sync(a, b) ==
  /\ a # b /\ (kn[a] # kn[b] \/ knows[a] # knows[b])
  /\ kn' = [kn EXCEPT ![a] = kn[a] \cup kn[b], ![b] = kn[a] \cup kn[b]]
  /\ knows' = [knows EXCEPT ![a] = knows[a] \cup knows[b], ![b] = knows[a] \cup knows[b]]
  /\ UNCHANGED <<ks, side, wr>>
Switch(s) == side # s /\ side' = s /\ UNCHANGED <<ks, kn, knows, wr>>

Init == /\ ks = <<[sup |-> {}, box |-> Parties, base |-> {}, hist |-> {}]>>
        /\ kn = [n \in Parties |-> {1}] /\ knows = [n \in Parties |-> {}] /\ side = "A" /\ wr = {}
Next == \/ \E a \in Parties : Remove(a) \/ Rotate(a) \/ Write(a)
        \/ End \/ \E s \in {"A", "B", "P"} : Switch(s)
        \/ \E a, b \in Parties : Sync(a, b)
        \/ \E n \in Parties, k, j \in Ids : HistAdd(n, k, j)
Spec == Init /\ [][Next]_vars

Ended == \E n \in Parties : "eB" \in knows[n]
\* no party opens the key of a write made where it was removed (A again once B's removal of it is void)
NoOpen == \A w \in wr :
  /\ "rA" \in w.rd => w.key \notin Opens("B")
  /\ "rB" \in w.rd /\ ~Ended => w.key \notin Opens("A")
Rest == /\ \A a, b \in Parties : kn[a] = kn[b] /\ knows[a] = knows[b]
        /\ \A n \in Parties : ~Pending(n) => ~(Due(n) /\ n \notin Gone(Reading(n)))
        /\ \A n \in Parties, k, j \in Ids : ~ENABLED HistAdd(n, k, j)
\* once the fork ended and all is quiet, A and C open every write C or A made
EndKeeps == Rest /\ Ended /\ "rA" \in knows["A"] => \A w \in wr : w.by # "B" => w.key \in Opens("A") \cap Opens("C")
Bounded == Len(ks) < MaxK
\* probes: C writes on both sides; a fork ends at rest
ProbeBoth == ~(\E v, w \in wr : v.by = "C" /\ w.by = "C" /\ v.rd = {"rA"} /\ w.rd = {"rB"})
ProbeEnd == ~(Rest /\ Ended /\ "rA" \in knows["A"] /\ \E w \in wr : w.rd = {"rB"} /\ w.by = "C")
====
