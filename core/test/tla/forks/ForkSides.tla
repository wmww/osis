---- MODULE ForkSides ----
\* issues/store-sides-found.md: which sides a store serves, under two forks
\* reaching one thing it keeps in a blind store. A side is a trust assignment: the
\* subset of the two forks' lowerings (1, 2) it trusts, so four sides. The
\* thing's epoch 1 is from before the forks and is taken in on every side.
\* An honest rotator of side s lists its side's head and makes an epoch taken
\* in on s alone (the worst case: it names both forks). The hostile party H,
\* of side HSide, rotates as often as MaxE lets, stating any side.
\* Rule (the sides the store tries; its head is the union of their heads):
\*   "enum"   the first B assignments, those trusting fewest forks first
\*            (today: SIDES_MAX);
\*   "stated" a rotation states its rotator's side; the store tries the sides
\*            the newest B statements state (epoch 1 states {}, trusting
\*            none of the forks it predates), each author's newest alone
\*            where PerAuthor.
\* Duty: a rotator whose side's head is still the epoch from before the forks,
\* once another side's rotation lists it, rotates to state its own side.
EXTENDS Naturals, FiniteSets

CONSTANTS Rule, B, Rotators, Readers, Hostile, HSide, PerAuthor, MaxE

Sides == SUBSET {1, 2}
\* fewest trusted first
Ord == <<{}, {1}, {2}, {1, 2}>>

VARIABLES ye
Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]
Eps == DOMAIN ye

\* ye[e]: by (author), side (where it is taken in), st (the side it states),
\* lists (the epochs it supersedes)
TakenOn(s, e) == e = 1 \/ ye[e].side = s
Head(s) == {e \in Eps : TakenOn(s, e) /\ ~\E j \in Eps : TakenOn(s, j) /\ e \in ye[j].lists}

Stmts == IF PerAuthor THEN {e \in Eps : ~\E j \in Eps : j > e /\ ye[j].by = ye[e].by} ELSE Eps
Newest(S, k) == {e \in S : Cardinality({j \in S : j > e}) < k}
Tried == IF Rule = "enum" THEN {Ord[i] : i \in 1..B}
         ELSE {ye[e].st : e \in Newest(Stmts, B)}
StoreHead == UNION {Head(s) : s \in Tried}

Rot(by, side, st) ==
  /\ Len(ye) < MaxE
  /\ ye' = Ext(ye, [by |-> by, side |-> side, st |-> st, lists |-> Head(side)])
Honest == \E s \in Rotators : Rot(<<"R", s>>, s, s)
Hostile1 == Hostile /\ \E st \in Sides : Rot(<<"H">>, HSide, st)

Init == ye = [i \in {1} |-> [by |-> <<"0">>, side |-> {}, st |-> {}, lists |-> {}]]
Next == Honest \/ Hostile1
Spec == Init /\ [][Next]_ye

\* every rotator whose side still reads the epoch from before the forks,
\* superseded on some other side, has rotated
DutyDone == \A s \in Rotators : ~(Head(s) = {1} /\ \E j \in Eps : 1 \in ye[j].lists)
\* Served: each reader's side's head is in the store's (its stamps and opens
\* are taken there), once the duty is done
Served == DutyDone => \A s \in Readers : Head(s) \subseteq StoreHead
\* ServedAlways: Served, the duty not awaited
ServedAlways == \A s \in Readers : Head(s) \subseteq StoreHead
\* Cost: sides the store walks and tries
Cost == Cardinality(Tried) <= B
====
