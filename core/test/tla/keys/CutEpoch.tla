---- MODULE CutEpoch ----
\* spec/keys.md §9 Taken in for writes (unbacked epochs): an honest write under
\* an epoch whose rotation commit a removal its writer had not received makes
\* invalid.
\* Thing T, read role alone. A (admin) removes W (writer) once (R: a rotation
\* boxing the holders A then knows but W, naming the commits of W A holds);
\* A may grant G read with history once (a rotation boxing G); Z (writer)
\* writes under a current epoch not blocked at it; Z and A rotate (`HRots`),
\* re-seal and make history adds at their upkeep. W, hostile, makes rotations at any time, ordered
\* before every other commit or after every one made yet (backdated or not),
\* boxing A and Z, and G or not (leaving one out blocks it at every honest
\* node knowing them: nobody writes under it), and hands each to any honest node at any time; honest
\* nodes sync whole from A or Z. G only reads (its own adds and re-seals would
\* hand on what it got from A and Z). A rotation of W is valid at
\* a node not holding R, and at one holding R only when ordered before R and
\* named by it.
\* Rule (which epochs take a write in; current always needs a valid rotation
\* commit):
\*   "rc": a valid rotation commit held (spec/keys.md §9 before the change);
\*   "cut": also one invalid only by a cut (ordered before R);
\*   "any": any rotation commit held, valid or not (the rule); its boxes give
\*     their secrets, and history carries it where a held write names it;
\*   "nocarry": "any", history carrying no epoch not established;
\*   "carryall": "any", history carrying every such epoch held.
EXTENDS Naturals, FiniteSets

CONSTANTS Rule, MaxH, MaxW, HRots

Honest == {"A", "Z", "G"}
Writers == {"A", "Z"}

\* cm: commits [k: "rot" (a rotation; "rem" is R, "grant" G's grant), by, key
\* (its order), boxes, lists, carry (the secrets its history box carries), cutc
\* (those of them carried as not established), names (R: W's commits A held),
\* e (a write's or history add's epoch), knowR (made holding R)]
VARIABLES cm, held, clock, nh, nw
vars == <<cm, held, clock, nh, nw>>
Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]
All == DOMAIN cm
Rots == {c \in All : cm[c].k \in {"rot", "rem", "grant"}}
Of(k) == {c \in All : cm[c].k = k}
RHeld(n) == Of("rem") \cap held[n] # {}
TheR == CHOOSE c \in Of("rem") : TRUE
GHeld(n) == Of("grant") \cap held[n] # {}

Valid(n, c) == cm[c].by # "W" \/ ~RHeld(n) \/ (cm[c].key < cm[TheR].key /\ c \in cm[TheR].names)
Allow(n, e) == CASE Rule = "rc" -> FALSE
              [] Rule = "cut" -> cm[e].key < cm[TheR].key
              [] OTHER -> TRUE
\* an epoch waits while its keyset is not held whole: an epoch it lists, or the
\* removal its rotator held (carried in its keyset, spec/keys.md §5)
RECURSIVE Waits(_, _)
Waits(n, e) == (cm[e].knowR /\ ~RHeld(n)) \/ \E j \in cm[e].lists : j \notin held[n] \/ Waits(n, j)
Est(n, e) == e \in held[n] /\ e \in Rots /\ Valid(n, e) /\ ~Waits(n, e)
Taken(n, e) == e \in held[n] /\ e \in Rots /\ (Valid(n, e) \/ Allow(n, e)) /\ ~Waits(n, e)
EstSet(n) == {e \in Rots : Est(n, e)}
Cur(n) == {e \in EstSet(n) : ~\E f \in EstSet(n) : e \in cm[f].lists}
Holders(n) == ({"A", "Z"} \cup (IF GHeld(n) THEN {"G"} ELSE {})) \cup (IF RHeld(n) THEN {} ELSE {"W"})

\* the secrets n holds: its boxes in held rotations taking writes in, and what
\* the history entries it opens carry
CarryAt(n, f) == (IF f \in held[n] THEN cm[f].carry ELSE {})
                 \cup UNION {cm[a].carry : a \in {a \in Of("add") \cap held[n] : cm[a].e = f}}
RECURSIVE Close(_, _)
Close(n, S) == LET S2 == S \cup UNION {CarryAt(n, f) : f \in S} IN IF S2 = S THEN S ELSE Close(n, S2)
BoxedAt(n, e) == n \in cm[e].boxes \/ \E a \in Of("reseal") \cap held[n] : cm[a].e = e /\ n \in cm[a].boxes
Sec(n) == Close(n, {e \in Rots : BoxedAt(n, e) /\ Taken(n, e)})
\* W reads whatever it is boxed, makes, or opens a history entry of
RECURSIVE WClose(_)
WClose(S) == LET S2 == S \cup UNION {cm[f].carry \cup UNION {cm[a].carry : a \in {a \in Of("add") : cm[a].e = f}} : f \in S} IN IF S2 = S THEN S ELSE WClose(S2)
WSec == WClose({e \in Rots : "W" \in cm[e].boxes \/ cm[e].by = "W"})

Named(n, x) == \E w \in Of("w") \cap held[n] : cm[w].e = x
\* history carries the established superseded epochs, and the epochs taking
\* writes in but not established that a held write names
Loose(n) == {x \in Sec(n) : Taken(n, x) /\ ~Est(n, x)}
CutCarry(n) == CASE Rule = "carryall" -> Loose(n)
               [] Rule = "nocarry" -> {}
               [] OTHER -> {x \in Loose(n) : Named(n, x)}
Carryable(n) == {x \in Sec(n) : Est(n, x) /\ x \notin Cur(n)} \cup CutCarry(n)

Blocked(n, e) == (RHeld(n) /\ ("W" \in cm[e].boxes \/ cm[e].by = "W"))
                 \/ \E h \in Holders(n) \ {"W"} : h \notin cm[e].boxes

New(c) == /\ cm' = Ext(cm, c)
          /\ held' = [held EXCEPT ![c.by] = @ \cup {Len(cm) + 1}]
          /\ clock' = clock + 1
RotOf(n, k, boxes, extra) ==
  [k |-> k, by |-> n, key |-> clock + 1, boxes |-> boxes, lists |-> Cur(n),
   carry |-> Carryable(n) \cup (Cur(n) \cap Sec(n)), cutc |-> CutCarry(n),
   names |-> extra, e |-> 0, knowR |-> k = "rem" \/ RHeld(n)]

HRot(n) == HRots /\ n \in Writers /\ nh < MaxH /\ nh' = nh + 1 /\ UNCHANGED nw
           /\ New(RotOf(n, "rot", Holders(n), {}))
Remove == Of("rem") = {} /\ UNCHANGED <<nh, nw>>
          /\ New(RotOf("A", "rem", Holders("A") \ {"W"}, {c \in held["A"] : cm[c].by = "W"}))
Grant == Of("grant") = {} /\ UNCHANGED <<nh, nw>>
         /\ New(RotOf("A", "grant", Holders("A") \cup {"G"}, {}))
HWrite(n) == n \in Writers /\ nh < MaxH /\ nh' = nh + 1 /\ UNCHANGED nw
             /\ \E e \in Cur(n) \cap Sec(n) : ~Blocked(n, e)
                  /\ New([k |-> "w", by |-> n, key |-> clock + 1, boxes |-> {}, lists |-> {}, carry |-> {}, cutc |-> {},
                          names |-> {}, e |-> e, knowR |-> RHeld(n)])
Missing(n, f) == (Carryable(n) \ CarryAt(n, f)) \ {f}
HAdd(n) == \E f \in Cur(n) \cap Sec(n) : ~Blocked(n, f) /\ Missing(n, f) # {}
             /\ UNCHANGED <<nh, nw>>
             /\ New([k |-> "add", by |-> n, key |-> clock + 1, boxes |-> {}, lists |-> {}, carry |-> Missing(n, f),
                     cutc |-> Missing(n, f) \cap CutCarry(n), names |-> {}, e |-> f, knowR |-> FALSE])
WRot == nw < MaxW /\ nw' = nw + 1 /\ UNCHANGED nh
        /\ \E b \in {{"A", "Z"}, {"A", "Z", "G"}}, key \in {0, clock + 1} :
             /\ cm' = Ext(cm, [k |-> "rot", by |-> "W", key |-> key, boxes |-> b \cup {"W"}, lists |-> {}, carry |-> {},
                               cutc |-> {}, names |-> {}, e |-> 0, knowR |-> FALSE])
             /\ held' = held
             /\ clock' = clock + 1
\* an honest node syncs all another holds; W hands on any of its own commits alone
Sync == \E n \in Honest, m \in Writers : ~(held[m] \subseteq held[n]) /\ held' = [held EXCEPT ![n] = @ \cup held[m]] /\ UNCHANGED <<cm, clock, nh, nw>>
\* a re-seal (spec/keys.md §14): a current holder lacking a box at a current epoch
\* (a box is encrypted under its holder's keyset, not under the epoch: a blocked one too)
Unboxed(n, f) == {h \in Holders(n) \ {"W"} : ~(h \in cm[f].boxes \/ \E a \in Of("reseal") \cap held[n] : cm[a].e = f /\ h \in cm[a].boxes)}
Reseal(n) == \E f \in Cur(n) \cap Sec(n) : Unboxed(n, f) # {}
               /\ UNCHANGED <<nh, nw>>
               /\ New([k |-> "reseal", by |-> n, key |-> clock + 1, boxes |-> Unboxed(n, f), lists |-> {}, carry |-> {}, cutc |-> {},
                       names |-> {}, e |-> f, knowR |-> FALSE])
WSend == \E n \in Honest, c \in All : cm[c].by = "W" /\ c \notin held[n] /\ held' = [held EXCEPT ![n] = @ \cup {c}] /\ UNCHANGED <<cm, clock, nh, nw>>

Init == /\ cm = <<[k |-> "rot", by |-> "A", key |-> 0, boxes |-> {"A", "Z", "W"}, lists |-> {}, carry |-> {}, cutc |-> {},
                   names |-> {}, e |-> 0, knowR |-> FALSE]>>
        /\ held = [n \in Honest |-> {1}]
        /\ clock = 1 /\ nh = 0 /\ nw = 0
Next == \/ \E n \in Writers : HRot(n) \/ HWrite(n)
        \/ \E n \in Writers : HAdd(n) \/ Reseal(n)
        \/ Remove \/ Grant \/ WRot \/ Sync \/ WSend
Spec == Init /\ [][Next]_vars

\* ---- properties
Settled == \A n \in Honest : held[n] = All /\ (n \in Writers => ~ENABLED HAdd(n) /\ ~ENABLED Reseal(n))
Readers == {"A", "Z"} \cup (IF Of("grant") # {} THEN {"G"} ELSE {})
\* settled, every honest write is taken in and read by every holder of read
Kept == Settled => \A w \in Of("w"), n \in Readers : Taken(n, cm[w].e) /\ cm[w].e \in Sec(n)
\* a write made holding the removal is read by no one it removed
NoGain == \A w \in Of("w") : cm[w].knowR => cm[w].e \notin WSec
\* no honest node holding R counts an epoch with no valid rotation commit current
NoCur == \A n \in Honest : RHeld(n) => \A e \in Cur(n) : Valid(n, e)
\* every epoch history carries as not established is named by a write: what a
\* hostile rotator makes alone costs no history entry
Bound == \A c \in All : \A x \in cm[c].cutc : \E w \in Of("w") : cm[w].e = x
\* probe: some honest write lands under one of W's epochs, and is read
Probe == ~(Settled /\ \E w \in Of("w") : cm[cm[w].e].by = "W" /\ \E n \in Readers : cm[w].e \in Sec(n) /\ Taken(n, cm[w].e) /\ RHeld(n))
====
