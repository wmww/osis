---- MODULE Strand ----
\* notes/keys.md, Lockouts: a writer may rotate a role and box
\* whom it likes (spec/keys.md §2 Who rotates, §12 Holders), so a hostile
\* writer H boxing only some holders strands every other one (spec/sync-status.md
\* §4 Stranded). Does a duty of the honest nodes heal every honest holder, at a
\* bounded cost, with no rotation war among honest writers?
\* One role of one thing. Holders: H (hostile writer), the honest writers
\* Honest (each may rotate), the readers Readers. Epoch 1 boxes every holder.
\* Commits: "rot" (a rotation: the epochs it lists, the holders it boxes by a
\* box that opens (box) and by one that opens nothing (junk: sealed to the
\* holder's keyset, so a node seeing it cannot tell), the earlier epochs whose
\* secrets its history box carries); "rs" (a re-seal: boxes to holder n at the
\* epochs es, spec/keys.md §14). Commits reach each node in the order they
\* were made (a commit arriving before what it lists only waits longer), at
\* any pace.
\* An honest rotation lists its rotator's current epochs, boxes every holder
\* whose keyset it holds (itself included), carries every secret it holds. A
\* node learns the keyset of each commit's author it holds (§12 Carried), and
\* of each node whose Stranded message it took (spec/sync-status.md §4).
\* Unknown: strings "w>n", w not holding n's keyset at first (an honest
\* rotation leaves n out, spec/keys.md §12 Seal).
\* Rule (an honest writer's upkeep, spec/keys.md §13):
\*   "none" (§13 Before encrypting before this model: a node left unboxed
\*     rotates only before it writes content; no write is modelled, so never),
\*   "strand" (the rule: a node that may rotate the role and holds no current
\*     epoch's secret rotates at its upkeep),
\*   "holders" (rejected: also rotates wherever a current epoch it holds has
\*     no box seen to some holder, the rotation's boxes judged against the
\*     holders).
\* AskRewrites: a re-seal a Stranded message asks for boxes the holder even
\* where a box to it is seen (a junk one looks like any other); else only
\* where none is (spec/keys.md §14 before this model).
\* QAny: H boxes anyone; else itself alone (every other holder stranded).
EXTENDS Naturals, FiniteSets, Sequences

CONSTANTS Honest, Readers, Rule, AskRewrites, Junk, Unknown, QAny, MaxQ

Nodes == Honest \cup Readers \cup {"H"}
\* cm: commits [k, by, lists, box, junk, hist, es, n]; hold: what each node
\* holds; keys: whose keyset each node holds; asks: Stranded messages taken
\* [from, to, cur] (one per current set: a report again with nothing new asks
\* nothing); met: asks answered; nq: H's rotations; nr: rotations per honest
\* node
VARIABLES cm, hold, keys, asks, met, nq, nr
vars == <<cm, hold, keys, asks, met, nq, nr>>
Size(f) == Cardinality(DOMAIN f)
Max(S) == CHOOSE x \in S : \A y \in S : y <= x
Ext(f, x) == [i \in 1..Size(f) + 1 |-> IF i <= Size(f) THEN f[i] ELSE x]

RotC(by, ls, bx, jk, hs) == [k |-> "rot", by |-> by, lists |-> ls, box |-> bx, junk |-> jk, hist |-> hs, es |-> {}, n |-> "none"]
RsC(by, es, n) == [k |-> "rs", by |-> by, lists |-> {}, box |-> {}, junk |-> {}, hist |-> {}, es |-> es, n |-> n]

Rot(n) == {c \in hold[n] : cm[c].k = "rot"}
Cur(n) == {c \in Rot(n) : ~\E d \in Rot(n) : c \in cm[d].lists}
\* n holds e's secret: its rotator, a box that opens, a re-seal, or the
\* history box of a later epoch it holds
RECURSIVE Sec(_, _)
Sec(n, c) == /\ c \in Rot(n)
             /\ \/ cm[c].by = n \/ n \in cm[c].box
                \/ \E r \in hold[n] : cm[r].k = "rs" /\ c \in cm[r].es /\ cm[r].n = n
                \/ \E g \in Rot(n) : g > c /\ c \in cm[g].hist /\ Sec(n, g)
Held(n) == {c \in Rot(n) : Sec(n, c)}
Stranded(n) == \A c \in Cur(n) : ~Sec(n, c)
\* a box w sees to n at c (any box: w cannot open another's)
Seen(w, n, c) == \/ n \in cm[c].box \cup cm[c].junk \/ cm[c].by = n
                 \/ \E r \in hold[w] : cm[r].k = "rs" /\ c \in cm[r].es /\ cm[r].n = n

\* ---- honest writers
\* the re-seal trigger: current epochs w holds, a holder w can seal to seen
\* without a box there
Missing(w, n) == {c \in Cur(w) : Sec(w, c) /\ ~Seen(w, n, c)}
Boxes(w) == {n \in Nodes : n \in keys[w]} \cup {w}
HRotDue(w) == \/ Rule # "none" /\ Stranded(w)
              \/ Rule = "holders" /\ \E n \in keys[w] : Missing(w, n) # {}
HRot(w) ==
  /\ HRotDue(w)
  /\ cm' = Ext(cm, RotC(w, Cur(w), Boxes(w), {}, Held(w)))
  /\ hold' = [hold EXCEPT ![w] = @ \cup {Size(cm) + 1}, !["H"] = @ \cup {Size(cm) + 1}]
  /\ nr' = [nr EXCEPT ![w] = @ + 1]
  /\ UNCHANGED <<keys, asks, met, nq>>
Reseal(w) == \E n \in keys[w] \ {w} :
  /\ Missing(w, n) # {}
  /\ cm' = Ext(cm, RsC(w, Missing(w, n), n))
  /\ hold' = [hold EXCEPT ![w] = @ \cup {Size(cm) + 1}, !["H"] = @ \cup {Size(cm) + 1}]
  /\ UNCHANGED <<keys, asks, met, nq, nr>>
\* an asked re-seal: at every current epoch held (AskRewrites), else at those
\* missing a box; the ask is met at the end of a complete pass begun after it,
\* so w holds what the asker held then
Answer(w) == \E a \in asks \ met :
  /\ a.to = w /\ \A c \in 1..Max(a.cur) : c \in hold[w]
  /\ LET es == IF AskRewrites THEN Cur(w) \cap Held(w) ELSE Missing(w, a.from) IN
       IF es = {} THEN UNCHANGED <<cm, hold>>
       ELSE /\ cm' = Ext(cm, RsC(w, es, a.from))
            /\ hold' = [hold EXCEPT ![w] = @ \cup {Size(cm) + 1}, !["H"] = @ \cup {Size(cm) + 1}]
  /\ met' = met \cup {a}
  /\ UNCHANGED <<keys, asks, nq, nr>>
\* a stranded honest node tells a node that may re-seal it, with its keys
Ask(n) == \E w \in Honest \ {n} :
  /\ Stranded(n)
  /\ [from |-> n, to |-> w, cur |-> Cur(n)] \notin asks
  /\ asks' = asks \cup {[from |-> n, to |-> w, cur |-> Cur(n)]}
  /\ keys' = [keys EXCEPT ![w] = @ \cup {n}]
  /\ UNCHANGED <<cm, hold, met, nq, nr>>

\* ---- H: rotates listing any of its current epochs, boxing anyone, junk to
\* anyone else, carrying every secret it holds or none; H holds every commit
\* (what it learns only widens its choices)
QRot == /\ nq < MaxQ
        /\ \E ls \in SUBSET Cur("H") \ {{}}, bx \in (IF QAny THEN SUBSET Nodes ELSE {{"H"}}), hs \in {{}, Held("H")} :
             \E jk \in (IF Junk THEN SUBSET (Nodes \ bx) ELSE {{}}) :
               /\ cm' = Ext(cm, RotC("H", ls, bx, jk, hs))
               /\ hold' = [hold EXCEPT !["H"] = @ \cup {Size(cm) + 1}]
        /\ nq' = nq + 1 /\ UNCHANGED <<keys, asks, met, nr>>

Deliver(n) == \E c \in DOMAIN cm \ hold[n] :
  /\ \A d \in 1..c - 1 : d \in hold[n]
  /\ hold' = [hold EXCEPT ![n] = @ \cup {c}]
  /\ keys' = [keys EXCEPT ![n] = @ \cup {cm[c].by}]
  /\ UNCHANGED <<cm, asks, met, nq, nr>>

Init == /\ cm = <<RotC("init", {}, Nodes, {}, {})>>
        /\ hold = [n \in Nodes |-> {1}]
        /\ keys = [n \in Nodes |-> Nodes \ {m \in Nodes : n \o ">" \o m \in Unknown}]
        /\ asks = {} /\ met = {} /\ nq = 0 /\ nr = [w \in Honest |-> 0]
HonestStep == \/ \E w \in Honest : HRot(w) \/ Reseal(w) \/ Answer(w)
              \/ \E n \in Honest \cup Readers : Ask(n)
Next == HonestStep \/ QRot \/ \E n \in Nodes \ {"H"} : Deliver(n)
Spec == Init /\ [][Next]_vars

\* settled: every commit everywhere, no honest duty left (H may stop here)
Settled == /\ \A n \in Nodes : hold[n] = DOMAIN cm
           /\ ~ENABLED HonestStep
\* Live: settled, no honest holder is stranded
Live == Settled => \A n \in Honest \cup Readers : ~Stranded(n)
\* Cost: each honest writer rotates at most once per rotation of H's (and
\* never without one): no rotation war
Cost == \A w \in Honest : nr[w] <= nq
\* probe: some honest node is stranded at some point (each config must fail it)
NeverStranded == \A n \in Honest \cup Readers : ~Stranded(n)
====
