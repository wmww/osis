---- MODULE ForkStore ----
\* notes/forks-principle.md (The store): a node keeping a unit in a blind store under a
\* direct fork. Account X = {P, L}: P removes L (rp), L backdates the removal
\* of P (r2). One unit of a thing rotated through X; W is a third party valid
\* on both sides, sided WSide, whose rotations box X at its side's keyset (so
\* valid on both sides and excluded on the other). The store took both
\* lowerings in one update (no order) unless StoreSide says otherwise; it holds
\* every rotation (role entries are taken on their own signature).
\* An epoch: who made it and the epochs it lists. Valid on side s: made by s's
\* party or by W. Taken in on s (Counts): valid there, not excluded there, and
\* every epoch it lists taken in there (Established: only with what it names).
\* Honest P and W rotate, stamp and delete by their own side. L is hostile: it
\* rotates listing any epochs, stamps under any key it holds and deletes what
\* the store lets it.
\* HeadRule (the store's head):
\*   "text"   the proposal before this model: every epoch of a rotation valid
\*            at the store's side (StoreSide; no order is the walk's side, z),
\*            applied or waiting, that no such rotation supersedes;
\*   "valid"  the review's (a): every epoch valid on some side, superseded
\*            there by valid rotations read from their commits alone;
\*   "union"  the rule: the head of every side (what that side takes in).
\* Del (what a Delete under head key k removes):
\*   "head"    anything (spec/sync-store.md §6 Delete today);
\*   "lineage" the review's fix: entries whose stamp epoch k is or descends
\*             from, by the lists of rotations read from their commits alone;
\*   "side"    the rule: an operation is taken where one side takes it whole,
\*             so some side has k at its head and takes the entry's stamp;
\*   "all"     only where every side taking the stamp has k at its head.
EXTENDS Naturals, FiniteSets

CONSTANTS HeadRule, Del, StoreSide, WSide, MaxE, MaxN

Sides == {"p", "z"}
Parties == {"P", "L", "W"}
SideOf(a) == CASE a = "P" -> "p" [] a = "L" -> "z" [] OTHER -> WSide

VARIABLES ye, en
vars == <<ye, en>>
Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]
Eps == DOMAIN ye

ValidOn(s, e) == ye[e].by \in {"0", "W"} \/ (ye[e].by = "P" /\ s = "p") \/ (ye[e].by = "L" /\ s = "z")
RECURSIVE Counts(_, _)
Counts(s, e) == /\ ValidOn(s, e)
                /\ ye[e].by = "W" => WSide = s
                /\ \A j \in ye[e].lists : Counts(s, j)
Head(s) == {e \in Eps : Counts(s, e) /\ ~\E j \in Eps : Counts(s, j) /\ e \in ye[j].lists}
ValidHead(s) == {e \in Eps : ValidOn(s, e) /\ ~\E j \in Eps : ValidOn(s, j) /\ e \in ye[j].lists}
StoreHead == CASE HeadRule = "text" -> ValidHead(StoreSide)
             [] HeadRule = "valid" -> ValidHead("p") \cup ValidHead("z")
             [] OTHER -> Head("p") \cup Head("z")
\* who holds an epoch's write key: its side's party of X, and W
Key(a, e) == CASE ye[e].by = "0" -> TRUE
             [] ye[e].by = "P" -> a \in {"P", "W"}
             [] ye[e].by = "L" -> a \in {"L", "W"}
             [] OTHER -> a = "W" \/ SideOf(a) = WSide

RECURSIVE Anc(_)
Anc(S) == LET T == S \cup UNION {ye[e].lists : e \in S} IN IF T = S THEN S ELSE Anc(T)
DelOK(k, x) == CASE Del = "head" -> TRUE
               [] Del = "lineage" -> x.e \in Anc({k})
               [] Del = "side" -> \E s \in Sides : k \in Head(s) /\ Counts(s, x.e)
               [] OTHER -> \A s \in Sides : Counts(s, x.e) => k \in Head(s)

Rot(a) ==
  /\ Len(ye) < MaxE
  /\ \E ls \in SUBSET Eps :
       /\ a # "L" => ls = Head(SideOf(a))
       /\ ye' = Ext(ye, [by |-> a, lists |-> ls])
  /\ UNCHANGED en
\* an entry is taken stamped only under a head write key
Stamp(a) ==
  /\ Cardinality(en) < MaxN
  /\ \E e \in Eps :
       /\ Key(a, e) /\ e \in StoreHead
       /\ a # "L" => e \in Head(SideOf(a))
       /\ en' = en \cup {[id |-> Cardinality(en) + 1, e |-> e, del |-> "none"]}
  /\ UNCHANGED ye
Delete(a) ==
  /\ \E x \in en, k \in Eps :
       /\ x.del = "none" /\ Key(a, k) /\ k \in StoreHead /\ DelOK(k, x)
       /\ a # "L" => (k \in Head(SideOf(a)) /\ Counts(SideOf(a), x.e))
       /\ en' = (en \ {x}) \cup {[x EXCEPT !.del = a]}
  /\ UNCHANGED ye

Init == ye = [i \in {1} |-> [by |-> "0", lists |-> {}]] /\ en = {}
Next == \E a \in Parties : Rot(a) \/ Stamp(a) \/ Delete(a)
Spec == Init /\ [][Next]_vars

\* Served (R1): the store takes what each side stamps under its own head
Served == \A s \in Sides : Head(s) \subseteq StoreHead
\* NoCrossDelete (R2): nobody deletes an entry whose stamp its own side does not take
NoCrossDelete == \A x \in en : x.del # "none" => Counts(SideOf(x.del), x.e)
\* Compact: each side still deletes what it takes, under any head key of its own
Compact == \A a \in {"P", "W"}, x \in en, k \in Eps :
             (x.del = "none" /\ Counts(SideOf(a), x.e) /\ k \in Head(SideOf(a)) /\ Key(a, k))
               => (k \in StoreHead /\ DelOK(k, x))
====
