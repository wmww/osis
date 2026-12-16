---- MODULE HostileRot ----
\* issues/simple-keys-build.md (Rotation, a hostile writer): W writes actor M and nothing else.
\* M reads A, A reads G; honest writers of each see everything at once. W signs key records of M:
\* boxing M's honest members or not, superseding M's current keys or none. An admin removes W
\* once, the removal carrying M's rotation; W signs nothing that counts after it.
\* A key record: thing, what it supersedes, whether it boxes the thing's honest members (d) and W
\*   (w), the keys of the actor below it is sealed to jointly (act), whether its base reaches the
\*   removal (kr).
\* A rotation of x is due when a current key of x: misses the removal in its base (M); names a
\*   superseded key of the actor below; or cannot be opened by x's honest writers. Strand "any":
\*   that last for any current key; "all": only when they open no current key.
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Strand, MaxH
VARIABLES ks, removed, hacts, hr
vars == <<ks, removed, hacts, hr>>

Things == {"M", "A", "G"}
Below(x) == IF x = "A" THEN "M" ELSE "A"
Ids == 1..Len(ks)
Of(x) == {k \in Ids : ks[k].t = x}
Cur(x) == {k \in Of(x) : \A j \in Ids : k \notin ks[j].sup}
Old(x) == Of(x) \ Cur(x)
\* M's honest members open an M key that boxes them; a key above through its joint box or their own
HOpen(k) == ks[k].d
RECURSIVE WOpen(_)
WOpen(k) == IF ks[k].t = "M" THEN ks[k].w ELSE ks[k].act # {} /\ \A j \in ks[k].act : WOpen(j)
Due(x) == \/ x = "M" /\ removed /\ \E k \in Cur(x) : ~ks[k].kr
          \/ x # "M" /\ \E k \in Cur(x) : ks[k].act \cap Old(Below(x)) # {}
          \/ IF Strand = "any" THEN \E k \in Cur(x) : ~HOpen(k) ELSE \A k \in Cur(x) : ~HOpen(k)
Key(x, sup, d, w, kr) == [t |-> x, sup |-> sup, d |-> d, w |-> w, kr |-> kr,
                      act |-> IF x = "M" THEN {} ELSE Cur(Below(x))]
Rotate(x) == /\ Due(x) /\ ks' = Append(ks, Key(x, Cur(x), TRUE, x = "M" /\ ~removed, removed))
             /\ hr' = [hr EXCEPT ![x] = @ + 1] /\ UNCHANGED <<removed, hacts>>
Hostile == /\ ~removed /\ hacts < MaxH /\ hacts' = hacts + 1
           /\ \E d \in BOOLEAN, sup \in {{}, Cur("M")} : ks' = Append(ks, Key("M", sup, d, TRUE, FALSE))
           /\ UNCHANGED <<removed, hr>>
Remove == /\ ~removed /\ removed' = TRUE /\ ks' = Append(ks, Key("M", Cur("M"), TRUE, FALSE, TRUE))
          /\ hr' = [hr EXCEPT !["M"] = @ + 1] /\ UNCHANGED hacts
Init == /\ ks = <<[t |-> "M", sup |-> {}, d |-> TRUE, w |-> TRUE, kr |-> FALSE, act |-> {}],
                  [t |-> "A", sup |-> {}, d |-> TRUE, w |-> FALSE, kr |-> FALSE, act |-> {1}],
                  [t |-> "G", sup |-> {}, d |-> TRUE, w |-> FALSE, kr |-> FALSE, act |-> {2}]>>
        /\ removed = FALSE /\ hacts = 0 /\ hr = [x \in Things |-> 0]
Next == (\E x \in Things : Rotate(x)) \/ Hostile \/ Remove
Spec == Init /\ [][Next]_vars

Quiet == \A x \in Things : ~Due(x)
\* when nothing is due, honest members open every current key, and every key a box above asks for
Live == Quiet => \A x \in Things : \A k \in Cur(x) : HOpen(k) /\ \A j \in ks[k].act : HOpen(j)
\* once W is removed and nothing is due, W opens no current key
Heal == Quiet /\ removed => \A x \in Things : \A k \in Cur(x) : ~WOpen(k)
\* M is rotated once per record W signed and once for the removal; a thing above at most once per
\* record of the thing below: twice per record W signed, and once
Work == hr["M"] <= hacts + 1 /\ hr["A"] <= 2 * hacts + 1 /\ hr["G"] <= hr["A"]
Probe == ~(Quiet /\ removed /\ hacts = MaxH)
====
