---- MODULE RosterServed ----
\* Design study: one thing T's roster served by the roster itself, between several nodes that each
\* hold part of it (NeverHeld.tla, rule "served", has one source that holds it whole).
\* World: T's founders A and B hold admin from its minting; P and N are granted ("give") and
\*   removed ("end") by either, each write made on what its author holds (`saw`, what a
\*   lowering's frontier lists) and naming what of it the author may hand on (`knows`: naming a
\*   write whose own basis is lost would hold the new one back for good). Every node wants T. Links never change: two nodes not linked never meet.
\* Validity: a write by a founder is void where a standing end of that founder was written without
\*   it. Two founders' ends of each other are a fork: a node reads by its side (its own end, else
\*   the one it held first, else a choice).
\* Meet(s, r): r proves its own holder to s, and s answers by its own roster alone:
\*   r holds a role there: every role write s holds with all that its author held (whole);
\*   r held one there and holds it no more, and r holds anything of T: what ended it (the notice);
\*   r unknown there, r no holder-to-be-served there but a holder at itself, s unknown to r: r
\*   shows s the grant r holds by (Intro); s then judges again at its next Meet;
\*   else nothing.
\*   r then judges its role over all it holds. None: it passes what ended it to the linked nodes
\*   it does not know removed (PassOn) and forgets T whole.
\* Controls: Intro FALSE, PassOn FALSE, Serve "key" (any node holding anything of T is served
\*   whole), Serve "silent" (an ended holder is told nothing), Causal FALSE (whole is all s holds), SideKept
\*   FALSE (a node forgetting T forgets its side of a fork too). Hostile: N never forgets.
\* ShowNewer: r shows its grant also to a node it knows as removed.
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Links, MaxW, Intro, PassOn, Serve, FounderEnds, Hostile, Given, Causal, SideKept, ShowNewer
\* told: (node, write) pairs a node got by PassOn alone
VARIABLES log, held, side, done, takes, told
vars == <<log, held, side, done, takes, told>>

Founders == {"A", "B"}
Nodes == {"A", "B", "P", "N"}
MaxS(S) == CHOOSE x \in S : \A y \in S : y <= x
Linked(a, b) == {a, b} \in Links
\* the founders' ends standing in H, read on side sd
FEnds(H) == {i \in H : log[i].k = "end" /\ log[i].who \in Founders}
Stand(H, sd) == IF Cardinality(FEnds(H)) < 2 THEN FEnds(H) ELSE {i \in FEnds(H) : log[i].by = sd}
Void(w, H, sd) == \E e \in Stand(H, sd) : log[e].who = log[w].by /\ w \notin log[e].saw
On(H, x) == {i \in H : log[i].who = x}
Valid(H, sd, x) == {i \in On(H, x) : ~Void(i, H, sd)}
\* 0 is T's record: H is what a node holds, {} only where it holds nothing of T
RoleIn(H, sd, x) ==
  /\ H # {}
  /\ IF x \in Founders THEN \A e \in Stand(H \ {0}, sd) : log[e].who # x
     ELSE LET V == Valid(H \ {0}, sd, x) IN V # {} /\ log[MaxS(V)].k = "give"
Role(a, x) == RoleIn(held[a], side[a], x)
\* what ended x's role in a's roster ({} where a knows nothing of x)
Notice(a, x) ==
  LET H == held[a] \ {0} V == Valid(H, side[a], x) IN
  IF Role(a, x) THEN {}
  ELSE IF x \in Founders THEN {e \in Stand(H, side[a]) : log[e].who = x}
  ELSE IF V # {} THEN {MaxS(V)}
  ELSE {e \in Stand(H, side[a]) : \E w \in On(H, x) : log[w].by = log[e].who /\ w \notin log[e].saw}
Known(a, x) == x \in Founders \/ On(held[a] \ {0}, x) # {}
Holds(r) == held[r] # {}
Give(a) == IF a \in Founders THEN {} ELSE {MaxS(Valid(held[a] \ {0}, side[a], a))}

\* r's side once it holds H
Sides(r, H) == IF Cardinality(FEnds(H \ {0})) < 2 THEN {"-"}
               ELSE IF r \in Founders THEN {r}
               ELSE IF side[r] # "-" THEN {side[r]}
               ELSE IF FEnds(held[r] \ {0}) # {} THEN {log[CHOOSE e \in FEnds(held[r] \ {0}) : TRUE].by}
               ELSE Founders

\* what s may hand on whole: with Causal only a write with all its author held held here (s can
\* hold one without: a grant shown to it, an end passed on to it)
Whole(s) == IF Causal THEN {w \in held[s] : w = 0 \/ log[w].knows \subseteq held[s]} ELSE held[s]
Served(s, r) ==
  IF ~Holds(s) THEN {}
  ELSE IF Role(s, r) THEN Whole(s)
  ELSE CASE ~Holds(r) -> {}
         [] Serve = "key" -> held[s]
         [] Serve = "silent" -> {}
         [] OTHER -> Notice(s, r)

\* r forgets T whole, passing on `why` to the linked nodes but `not` it does not know removed
Forget(r, not, why) ==
  LET to == IF ~PassOn THEN {} ELSE
            {q \in Nodes \ not : Linked(r, q) /\ Holds(q) /\ (Known(r, q) => Role(r, q))}
  IN /\ held' = [q \in Nodes |-> IF q = r THEN {} ELSE IF q \in to THEN held[q] \cup why ELSE held[q]]
     /\ \E f \in [to -> {"-", "A", "B"}] :
          /\ \A q \in to : f[q] \in Sides(q, held[q] \cup why)
          \* r keeps the side it took: its own decision, no data of T
          /\ side' = [q \in Nodes |-> IF q \in to THEN f[q] ELSE IF q = r /\ ~SideKept THEN "-" ELSE side[q]]
     /\ told' = {t \in told : t[1] # r} \cup UNION {{q} \X (why \ held[q]) : q \in to}
     /\ UNCHANGED takes
\* r, told by another's passing on that its role ended, judges so by itself
Leave(r) == /\ Holds(r) /\ ~Role(r, r) /\ ~(Hostile /\ r = "N")
            /\ Forget(r, {r}, Notice(r, r)) /\ UNCHANGED <<log, done>>
\* r takes in what s serves it, judges, and forgets or keeps
Take(s, r) ==
  /\ Linked(s, r) /\ ~(Served(s, r) \subseteq held[r])
  \* holding nothing of T, r comes in by no node of the side it did not take
  /\ SideKept => Holds(r) \/ side[r] = "-" \/ side[s] \in {"-", side[r]}
  /\ LET H == held[r] \cup Served(s, r) IN \E sd \in Sides(r, H) :
       IF RoleIn(H, sd, r) \/ (Hostile /\ r = "N")
       THEN /\ held' = [held EXCEPT ![r] = H] /\ side' = [side EXCEPT ![r] = sd]
            /\ told' = told \ ({r} \X Served(s, r))
            /\ takes' = IF done /\ ~Holds(r) /\ takes[r] < 4 THEN [takes EXCEPT ![r] = @ + 1] ELSE takes
       ELSE Forget(r, {s, r}, Served(s, r) \cap (FEnds(H \ {0}) \cup On(H \ {0}, r)))
  /\ UNCHANGED <<log, done>>
\* r shows s the grant it holds by
Show(r, s) ==
  /\ Intro /\ Linked(s, r) /\ Holds(s) /\ Holds(r) /\ Role(r, r)
  /\ ~Role(s, r) /\ (ShowNewer \/ ~Known(r, s))
  /\ ~(Give(r) \subseteq held[s])
  /\ LET H == held[s] \cup Give(r) IN \E sd \in Sides(s, H) :
       held' = [held EXCEPT ![s] = H] /\ side' = [side EXCEPT ![s] = sd]
  /\ UNCHANGED <<log, done, takes, told>>

Write(a, k, x) ==
  /\ ~done /\ Len(log) < MaxW /\ Role(a, a)
  /\ (k = "give") = ~Role(a, x)
  /\ x \in Founders => k = "end" /\ x # a /\ Cardinality(FEnds(1..Len(log))) < FounderEnds
  /\ LET i == Len(log) + 1 w == [k |-> k, who |-> x, by |-> a, knows |-> Whole(a), saw |-> held[a]] IN
     /\ log' = Append(log, w)
     /\ held' = [held EXCEPT ![a] = @ \cup {i}]
     \* a's own end decides its side
     /\ side' = IF x \in Founders /\ FEnds(held[a] \ {0}) # {} THEN [side EXCEPT ![a] = a] ELSE side
  /\ UNCHANGED <<done, takes, told>>

Init == /\ log = IF Given THEN <<[k |-> "give", who |-> "P", by |-> "A", knows |-> {0}, saw |-> {0}],
                                  [k |-> "give", who |-> "N", by |-> "A", knows |-> {0, 1}, saw |-> {0, 1}]>> ELSE <<>>
        /\ held = [n \in Nodes |-> IF Given THEN {0, 1, 2} ELSE IF n \in Founders THEN {0} ELSE {}]
        /\ side = [n \in Nodes |-> "-"] /\ done = FALSE /\ takes = [n \in Nodes |-> 0] /\ told = {}
\* a node judging its own role ended leaves before anything else happens: that is local
Leaving == \E a \in Nodes : Holds(a) /\ ~Role(a, a) /\ ~(Hostile /\ a = "N")
Sync == \/ ~Leaving /\ \E a, b \in Nodes : a # b /\ (Take(a, b) \/ Show(a, b))
        \/ \E a \in Nodes : Leave(a)
Next == \/ \E a \in Founders, x \in Nodes, k \in {"give", "end"} : Write(a, k, x)
        \/ Sync
        \/ ~done /\ done' = TRUE /\ UNCHANGED <<log, held, side, takes, told>>
Spec == Init /\ [][Next]_vars

Settled == done /\ ~ENABLED Sync
\* linked nodes that both hold a role (each by its own roster) on one side hold the same roster
Converge == Settled => \A a, b \in Nodes :
  Linked(a, b) /\ Holds(a) /\ Holds(b) /\ Role(a, a) /\ Role(b, b) /\ side[a] = side[b] => Whole(a) = Whole(b)
\* a node some linked node knows removed, the two on one side, holds nothing
Learns == Settled => \A a, r \in Nodes :
  Linked(a, r) /\ Holds(a) /\ Notice(a, r) # {} /\ side[a] = side[r] /\ ~(Hostile /\ r = "N") => ~Holds(r)
\* a granted node linked to a holder that knows it holds
GetsIn == Settled => \A a, r \in Nodes :
  Linked(a, r) /\ Role(a, r) /\ (Holds(r) \/ side[r] = "-" \/ side[a] \in {"-", side[r]}) => Holds(r)
\* both founders' ends reach both founders where they are linked
ForkSeen == Settled /\ Cardinality(FEnds(1..Len(log))) = 2 /\ Linked("A", "B") => \A f \in Founders : FEnds(1..Len(log)) \subseteq held[f]
LaterOk(r, w, B) ==
  LET K == B \ {0} IN
  (On(K, r) # {} /\ ~RoleIn(B, "-", r) /\ log[w].who # r /\ w \notin FEnds(held[r] \ {0}))
     => \/ \E g \in held[r] \ {0} : log[g].who = r /\ log[g].k = "give" /\ g \notin K
        \/ Role(r, r) /\ LET V == Valid(K, "-", r) IN
             IF V # {} THEN MaxS(V) \in held[r] ELSE Stand(K, "-") \subseteq held[r]
\* no node holds a role write whose author knew that node removed, but what ended it, unless the
\* node holds a grant of its own that author did not know, or holds that end, void there. Apart: what a node leaving passed on
\* of its own end, not knowing the receiver was removed before (told)
NoLater == \A r \in {"P", "N"} : \A w \in held[r] \ {0} : <<r, w>> \in told \/ LaterOk(r, w, log[w].knows)
\* the same over all its author held, named or not
NoLaterSaw == \A r \in {"P", "N"} : \A w \in held[r] \ {0} : <<r, w>> \in told \/ LaterOk(r, w, log[w].saw)
\* after Done no node comes in again and again
NoLoop == \A r \in Nodes : takes[r] <= 3
====
