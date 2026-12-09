---- MODULE ForkRemoval ----
\* notes/role-inputs-design.md (Stale from the state; Forks): key judgements
\* read the `secrets.0` state, so a rotation's removals at the epochs it lists
\* reach a node whether or not the rotation supersedes them there: its
\* `secrets.0` part applies while its epoch waits (another side's rotation,
\* whose keyset or boxes name a lowering this side defeats; or one of this
\* side whose inputs have not arrived). A holder whose box at a current epoch
\* the state holds removed is left out with nothing recorded, judged as boxed
\* at each of its keysets, a superseded one among them: the epoch is blocked
\* and a node that may rotate rotates first (a forced rotation).
\* Question: is the cost bounded, or do the sides ping-pong?
\* One thing, one role, holder H boxed at every epoch. Epoch 0 is made before
\* the fight (shared). Nodes of side p and z rotate; N (if in Nodes) holds
\* neither lowering, so its rotations name none and are shared: established
\* on both sides. A side's rotation is established on its own side alone.
\* Every rotation's removal applies at every node holding it (worst case: its
\* `secrets.0` part names nothing excluded).
\* List: what a rotation lists. "current" (the rule, spec/keys.md §1: the
\*   current and unsuperseded epochs at the rotator, here its current ones),
\*   "state" (control: every epoch the node's keyset state holds live, the
\*   other side's and waiting ones included).
\* Waits: a rotation of the node's own side may arrive waiting (its inputs not
\*   yet held), applied but establishing nothing until it Arrives.
\* Keys: the `keys.0` per-role field. "map" (the rule: every keyset written,
\*   removed by the rotation listing it, its record kept as a tombstone naming
\*   its rotation commit), "register" (control: one keyset per role, the
\*   greatest write wins).
EXTENDS Naturals, FiniteSets, Sequences

CONSTANTS Nodes, MaxSpont, MaxR, List, Waits, Keys

Side(n) == IF n = "N" THEN "shared" ELSE IF n \in {"b1", "b2"} THEN "p" ELSE "z"

VARIABLES rots, held, waits, spont
vars == <<rots, held, waits, spont>>

Ids == 1..Len(rots)
Shared(i) == i = 0 \/ rots[i].side = "shared"
Est(n, i) == i = 0 \/ (i \in held[n] /\ i \notin waits[n] /\ rots[i].side \in {"shared", Side(n)})
Sup(n, e) == \E i \in held[n] : Est(n, i) /\ e \in rots[i].lists
Cur(n) == {e \in {0} \cup held[n] : Est(n, e) /\ ~Sup(n, e)}
Removed(n, e) == \E i \in held[n] : e \in rots[i].lists
Blocked(n) == {e \in Cur(n) : Removed(n, e)}
Live(n) == {e \in {0} \cup held[n] : ~Removed(n, e)}
ListOf(n) == IF List = "current" THEN Cur(n) ELSE Live(n)
\* the keyset records the node's keys.0 state holds (live or removed)
KeyRecords(n) ==
  IF Keys = "map" THEN {0} \cup held[n]
  ELSE {CHOOSE i \in {0} \cup held[n] : \A j \in {0} \cup held[n] : j <= i}

Init ==
  /\ rots = <<>>
  /\ held = [n \in Nodes |-> {}]
  /\ waits = [n \in Nodes |-> {}]
  /\ spont = [n \in Nodes |-> 0]

Rotate(n) ==
  /\ Len(rots) < MaxR
  /\ Blocked(n) # {} \/ spont[n] < MaxSpont
  /\ LET k == Len(rots) + 1
         forced == Blocked(n) # {}
     IN /\ rots' = Append(rots, [side |-> Side(n), lists |-> ListOf(n), by |-> n,
                                 forced |-> forced, blk |-> Blocked(n),
                                 trig |-> {i \in held[n] : rots[i].lists \cap Blocked(n) # {}}])
        /\ held' = [held EXCEPT ![n] = @ \cup {k}]
        /\ spont' = IF forced THEN spont ELSE [spont EXCEPT ![n] = @ + 1]
        /\ UNCHANGED waits

Deliver(n, i) ==
  /\ i \in Ids /\ i \notin held[n]
  /\ held' = [held EXCEPT ![n] = @ \cup {i}]
  /\ \/ UNCHANGED waits
     \/ /\ Waits /\ rots[i].side = Side(n)
        /\ waits' = [waits EXCEPT ![n] = @ \cup {i}]
  /\ UNCHANGED <<rots, spont>>

Arrive(n, i) ==
  /\ i \in waits[n]
  /\ waits' = [waits EXCEPT ![n] = @ \ {i}]
  /\ UNCHANGED <<rots, held, spont>>

Next == \E n \in Nodes : Rotate(n) \/ \E i \in Ids : Deliver(n, i) \/ Arrive(n, i)
Spec == Init /\ [][Next]_vars

ForcedBy(n) == {i \in Ids : rots[i].by = n /\ rots[i].forced}

\* Each epoch blocks a node at most once: the forced rotation lists it, so it
\* is superseded there for good.
OncePerEpoch ==
  \A n \in Nodes : \A i, j \in ForcedBy(n) : i # j => rots[i].blk \cap rots[j].blk = {}

\* Without waits, only a shared epoch (current on both sides) is ever blocked:
\* a side's rotation lists only epochs of its side or shared, and is current
\* nowhere else. So a node's forced rotations are at most the shared epochs:
\* no ping-pong.
BlockedShared == \A i \in Ids : rots[i].forced => \A e \in rots[i].blk : Shared(e)
SharedBound ==
  \A n \in Nodes : Cardinality(ForcedBy(n)) <= Cardinality({e \in {0} \cup Ids : Shared(e)})

\* One rotation another side applies costs a node at most one rotation.
OncePerForeign ==
  \A n \in Nodes : \A i, j \in ForcedBy(n) : i # j =>
    {t \in rots[i].trig \cap rots[j].trig : rots[t].side # Side(n)} = {}

\* The fork's keysets are all in the state: every current epoch's rotation
\* commit (so its rotator) is read from the keys.0 state.
RotatorKnown == \A n \in Nodes : Cur(n) \subseteq KeyRecords(n)

\* A probe: some forced rotation happens (the invariants above are not vacuous).
NoForced == \A i \in Ids : ~rots[i].forced
====
