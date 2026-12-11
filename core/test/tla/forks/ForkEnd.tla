---- MODULE ForkEnd ----
\* issues/no-order-takes-the-backdaters-side.md (a fight ends when a party is
\* removed on every side): is "ended" well defined over nested and
\* overlapping fights? Parties A, B, C of one account, each able to lower any
\* other (admins). Candidate lowerings Cand, each [id, by, of, ts]: a
\* self-removal has by = of. A node holds a set H of them (Deliver: any
\* order). Two held lowerings each removing the other's author are a fight
\* (stamps chosen by their authors, neither seeing the other). A side fixes,
\* per fight not ended, which of its two applies; an ended fight's winner
\* applies on every side. Per side the walk applies lowerings in stamp order,
\* each only where its author is not removed by one applied before it.
\* A fight ends when the author of one of its lowerings is removed on every
\* side (by another lowering, or by itself): the other lowering wins. Ended(H)
\* is the least fixpoint from no fight ended (ending a fight only drops
\* sides, so "removed on every side" only grows).
EXTENDS Naturals, FiniteSets

CONSTANTS Cand

\* a: A removes B; b: B removes A, backdated (fight 1); c: C removes B (ends
\* fight 1 for A); d: B removes C, backdated before c (fight 2, nested: the
\* removal ending fight 1 is in it); e: B removes itself; f: C removes A
L(id, by, of, ts) == [id |-> id, by |-> by, of |-> of, ts |-> ts]
All == {L("a", "A", "B", 2), L("b", "B", "A", 1), L("c", "C", "B", 5), L("d", "B", "C", 4), L("e", "B", "B", 6), L("f", "C", "A", 7)}
NoD == All \ {L("d", "B", "C", 4)}
NoF == All \ {L("f", "C", "A", 7)}
NoDF == NoD \ {L("f", "C", "A", 7)}

VARIABLES H
vars == <<H>>

Fights(S) == {F \in SUBSET S : Cardinality(F) = 2 /\
               \E l, m \in F : l # m /\ l.of = m.by /\ m.of = l.by /\ l.by # l.of /\ m.by # m.of}
Other(F, l) == CHOOSE m \in F : m # l
\* the sides over the live fights E leaves open: one chosen lowering each
Sides(S, E) == LET live == Fights(S) \ {e.f : e \in E} IN
  {c \in [live -> UNION live] : \A F \in live : c[F] \in F}
Winners(E) == {e.w : e \in E}
Losers(S, E) == {Other(e.f, e.w) : e \in E}
\* does lowering l apply at side c: held, not the loser of an ended fight, chosen
\* where its fight is live, and its author not removed by one applied earlier
RECURSIVE Applies(_, _, _, _)
Applies(S, E, c, l) ==
  /\ l \in S /\ l \notin Losers(S, E)
  /\ \A F \in DOMAIN c : l \in F => c[F] = l
  /\ ~\E m \in S : m.ts < l.ts /\ m.of = l.by /\ Applies(S, E, c, m)
Removed(S, E, c, x) == \E l \in S : l.of = x /\ Applies(S, E, c, l)
Everywhere(S, E, x) == \A c \in Sides(S, E) : Removed(S, E, c, x)
\* fights E leaves live that end now, with their winner
Ends(S, E) == {[f |-> F, w |-> l] : <<F, l>> \in {<<F, l>> \in (Fights(S) \ {e.f : e \in E}) \X S :
                 l \in F /\ Everywhere(S, E, Other(F, l).by)}}
RECURSIVE Lfp(_, _)
Lfp(S, E) == LET N == Ends(S, E) IN IF N \subseteq E THEN E ELSE Lfp(S, E \cup N)
Ended(S) == Lfp(S, {})

Init == H = {}
Deliver == \E l \in Cand \ H : H' = H \cup {l}
Spec == Init /\ [][Deliver]_vars

\* Mono: ending fights never makes another unendable (so any order of ending
\* reaches Ended: well defined, order independent)
Pairs(S) == {[f |-> F, w |-> l] : <<F, l>> \in {<<F, l>> \in Fights(S) \X S : l \in F}}
OneEach(E) == \A x, y \in E : x.f = y.f => x = y
Mono == \A E1, E2 \in SUBSET Pairs(H) :
          (OneEach(E2) /\ E1 \subseteq E2) => {e \in Ends(H, E1) : e.f \notin {x.f : x \in E2}} \subseteq Ends(H, E2)
\* One: an ended fight has one winner (not both authors removed on every side)
One == \A e1, e2 \in Ended(H) : e1.f = e2.f => e1.w = e2.w
\* Stays: a fight once ended stays ended as more lowerings arrive (an action property)
Stays == [][\A e \in Ended(H) : e \in Ended(H')]_vars
\* probe: some fight ends
NeverEnds == Ended(H) = {}
\* Today: with no lowering beyond the fights' own, nothing ends
Today == (\A l \in H : \E F \in Fights(H) : l \in F) => Ended(H) = {}
====
