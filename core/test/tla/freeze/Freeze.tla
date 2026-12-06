---- MODULE Freeze ----
\* The grant that makes a role of D boxed (spec/crypto.md §4 Derived epochs,
\* Freezing) against a random D, one sync role (read moves with it). Tess's
\* rule: whatever one may do on D, and what it gives, is the same whether D's
\* role was derived or random.
\*
\* D minted with M. Through M: readers r1, r2 (may-grant), p (sync only,
\* may-grant), m (a writer: rotates D and re-seals). Outside M: g1, g2 granted
\* by r1, r2 or p; h granted by g1 (read, may-grant). Holders are boxed; "M"
\* is the box to M, which every node through M opens. A frozen epoch is the
\* derivation at an epoch of M (its id that epoch); a junk one (hostile r1) is
\* a secret of r1's choice (id 10 + that epoch), boxed to M as junk. A node
\* through M derives the epoch its epoch of M names whatever the keyset says: an
\* epoch with keyed FALSE is such a derivation no frozen keyset names, current
\* only at nodes through M. Steps: "T" the true step key of
\* an epoch, "J" junk. A claim is found only under a published step key.
\* Delivery is global, but a grant may be blind: written without knowing an
\* earlier freeze (and at a lagging view of M).
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS
  World,          \* "der": D's sync derived until a grant outside M; "rnd": random, boxed to M
  Writer,         \* m acts (the rotations and re-seals due); FALSE: no writer ever acts
  Junk,           \* r1 is hostile: its writes carry junk step keys, its freeze a junk secret
  Steps,          \* design: an epoch's step keys are those published by the readers whose
                  \* claims use them; control FALSE: one, written by whoever makes the epoch
  AllFreezes,     \* design: every frozen keyset counts; control FALSE: the first by key order
  FrozenByRecord, \* control TRUE: a frozen epoch is current only while D's record grant stands
  Derive,         \* design: a node through M derives the frozen epoch at the epoch of M a
                  \* frozen keyset names; control FALSE: it holds what the box to M carries
  Refreeze        \* design: a grant boxing a frozen epoch no frozen keyset names writes one;
                  \* control FALSE: it boxes it alone

None == "none"
MSide == {"r1", "r2", "p", "m"}
Outs == {"g1", "g2", "h"}
Granters(q) == IF q = "h" THEN {"g1"} ELSE {"r1", "r2", "p"}
Reader(a) == a \in {"r1", "r2", "m", "g1", "g2", "h"} /\ a /= "p"

VARIABLES mE, closed, eps, sup, zeroDead, first, box, steps, claims, granted, gotBox, refused
vars == <<mE, closed, eps, sup, zeroDead, first, box, steps, claims, granted, gotBox, refused>>

Hostile(a) == Junk /\ a = "r1"
\* sync-only grantees read nothing, so write no claim
ReadsD(q) == IF q \in Outs THEN granted[q] \notin {None, "p"} ELSE q /= "p"

Init ==
  /\ mE = 1 /\ closed = FALSE /\ zeroDead = FALSE /\ first = None /\ refused = FALSE
  /\ granted = [q \in Outs |-> None] /\ gotBox = [q \in Outs |-> FALSE] /\ claims = {}
  /\ IF World = "rnd"
     THEN /\ eps = {[id |-> 100, kind |-> "rnd", me |-> 1, junk |-> FALSE, keyed |-> TRUE]}
          /\ box = {<<"M", 100>>} /\ steps = {<<100, "T">>} /\ sup = {}
     ELSE /\ eps = {} /\ box = {} /\ steps = {} /\ sup = {}

Current(e) ==
  /\ e \in eps /\ e.id \notin sup
  /\ e.kind = "frz" => /\ ~zeroDead
                       /\ AllFreezes \/ e.id = first
                       /\ FrozenByRecord => ~closed
\* a derivation no frozen keyset names is known only through M
CurAt(n, e) == Current(e) /\ (n \in Outs => e.keyed)
\* derived, not yet shared: every node through M derives its epoch
Unshared == World = "der" /\ eps = {}

Holds(n, e) ==
  IF n \in Outs THEN <<n, e.id>> \in box
  ELSE /\ ~closed
       /\ \/ e.kind = "frz" /\ ~e.junk
          \/ <<"M", e.id>> \in box
          \/ n = "r1" /\ e.junk
HeldCur(n) == {e \in eps : CurAt(n, e) /\ Holds(n, e)}

Found(q, e) == \E k \in {"T", "J"} : <<q, e.id, k>> \in claims /\ <<e.id, k>> \in steps /\ k = "T"
Stranded(q) == ~\E e \in HeldCur(q) : Found(q, e)

Stale(e) == e.me < mE
MayW == Writer /\ ~closed
Due ==
  \/ \E e \in eps : CurAt("m", e) /\ (Stale(e) \/ ~Holds("m", e) \/ ~e.keyed)
  \/ \E e \in eps : e.id \notin sup /\ ~zeroDead /\ ~Current(e)  \* withdraws

\* step keys a reader's commit publishes at the epochs its claims go to
StepsBy(a, es) ==
  IF ~Steps \/ ~Reader(a) THEN {}
  ELSE IF Hostile(a) THEN {<<e.id, "J">> : e \in es}
  ELSE {<<e.id, "T">> : e \in es}
ClaimsBy(a, q, es) ==
  IF Reader(a) /\ ~Hostile(a) THEN {<<q, e.id, "T">> : e \in es} ELSE {}

Freeze(a, q, v, blind, before) ==
  LET fid == IF Hostile(a) THEN 10 + v ELSE v
      f == [id |-> fid, kind |-> "frz", me |-> v, junk |-> Hostile(a), keyed |-> TRUE]
      \* the derivation a junk keyset's epoch of M names, at nodes through M
      d == [id |-> v, kind |-> "frz", me |-> v, junk |-> FALSE, keyed |-> FALSE]
  IN IF ~Steps /\ ~Reader(a)
     THEN \* the frozen keyset must carry a step key, which needs read
          /\ refused' = TRUE
          /\ UNCHANGED <<eps, box, steps, claims, first, granted, gotBox>>
     ELSE /\ eps' = IF ~Hostile(a) THEN {x \in eps : x.id /= fid} \cup {f}
                    ELSE IF Derive /\ ~\E x \in eps : x.id = v THEN eps \cup {f, d}
                    ELSE eps \cup {f}
          /\ box' = box \cup {<<q, fid>>} \cup (IF Hostile(a) THEN {} ELSE {<<"M", fid>>})
          /\ steps' = steps \cup
               (IF Steps THEN StepsBy(a, {f})
                ELSE IF \E s \in steps : s[1] = fid THEN {}
                ELSE {<<fid, IF Hostile(a) THEN "J" ELSE "T">>})
          /\ claims' = claims \cup ClaimsBy(a, q, {f})
          /\ first' = IF ~blind \/ before THEN fid ELSE first
          /\ granted' = [granted EXCEPT ![q] = a]
          /\ gotBox' = [gotBox EXCEPT ![q] = TRUE]
          /\ UNCHANGED refused

Grant(a, q) ==
  /\ granted[q] = None /\ a \in Granters(q)
  /\ a \in MSide => ~closed
  /\ a \in Outs => granted[a] \in {"r1", "r2"}
  /\ \/ /\ World = "der" /\ a \in MSide
        /\ \E v \in 1..mE, blind \in BOOLEAN, before \in BOOLEAN :
             /\ blind => ~Unshared
             /\ ~blind => Unshared
             /\ Freeze(a, q, v, blind, before)
     \/ /\ ~Unshared
        /\ LET es == HeldCur(a)
               un == IF Refreeze THEN {e \in es : ~e.keyed} ELSE {}
           IN
           /\ eps' = (eps \ un) \cup {[e EXCEPT !.keyed = TRUE] : e \in un}
           /\ box' = box \cup {<<q, e.id>> : e \in es}
           /\ steps' = steps \cup StepsBy(a, {e \in es : Hostile(a) \/ <<e.id, "T">> \notin steps})
           /\ claims' = claims \cup ClaimsBy(a, q, es)
           /\ granted' = [granted EXCEPT ![q] = a]
           /\ gotBox' = [gotBox EXCEPT ![q] = es /= {}]
           /\ UNCHANGED <<first, refused>>
  /\ UNCHANGED <<mE, closed, sup, zeroDead>>

MRot == mE = 1 /\ ~closed /\ mE' = 2
        /\ UNCHANGED <<closed, eps, sup, zeroDead, first, box, steps, claims, granted, gotBox, refused>>

Close == ~closed /\ closed' = TRUE
         /\ UNCHANGED <<mE, eps, sup, zeroDead, first, box, steps, claims, granted, gotBox, refused>>

WRot ==
  /\ MayW /\ ~Unshared /\ Due
  /\ LET w == 100 + Cardinality(eps)
         hs == {q \in Outs : granted[q] /= None}
     IN /\ eps' = eps \cup {[id |-> w, kind |-> "rnd", me |-> mE, junk |-> FALSE, keyed |-> TRUE]}
        /\ sup' = sup \cup {e.id : e \in eps}
        /\ zeroDead' = TRUE
        /\ box' = box \cup {<<"M", w>>} \cup {<<q, w>> : q \in hs}
        /\ steps' = steps \cup {<<w, "T">>}
        /\ claims' = claims \cup {<<q, w, "T">> : q \in hs}
  /\ UNCHANGED <<mE, closed, first, granted, gotBox, refused>>

\* re-seal a stranded holder (its report), with its claim
ResealDue(q) ==
  /\ MayW /\ granted[q] /= None /\ Stranded(q)
  /\ \E e \in HeldCur("m") : <<q, e.id>> \notin box \/ <<q, e.id, "T">> \notin claims
Reseal(q) ==
  /\ ResealDue(q)
  /\ LET es == HeldCur("m") IN
     /\ box' = box \cup {<<q, e.id>> : e \in es}
     /\ claims' = claims \cup {<<q, e.id, "T">> : e \in es}
     /\ steps' = steps \cup StepsBy("m", {e \in es : <<e.id, "T">> \notin steps})
  /\ UNCHANGED <<mE, closed, eps, sup, zeroDead, first, granted, gotBox, refused>>

Next ==
  \/ \E q \in Outs, a \in MSide \cup Outs : Grant(a, q)
  \/ MRot \/ Close \/ WRot
  \/ \E q \in Outs : Reseal(q)

Spec == Init /\ [][Next]_vars

\* writer duties done (none when no writer acts)
Quiet == ~(MayW /\ ~Unshared /\ Due) /\ \A q \in Outs : ~ResealDue(q)
Honest(q) == granted[q] /= None /\ ~Hostile(granted[q])

\* Whoever may grant can (a sync-only granter on a derived thing included).
NoRefuse == ~refused
\* No writer acting: a grantee boxed by its grant still holds a current epoch
\* (a concurrent freeze, the mint admin's close end nothing).
HeldNoWriter == ~Writer => \A q \in Outs : Honest(q) /\ gotBox[q] => HeldCur(q) /= {}
\* No writer acting: an honest reader's grantee finds its claim (a junk or
\* missing step key of another's denies it nothing).
ReaderClaims == ~Writer =>
  \A q \in Outs : Honest(q) /\ Reader(granted[q]) /\ gotBox[q] => ~Stranded(q)
\* Writer duties done (while a writer stands): every grantee finds its claim at
\* a current epoch, and every reader through M holds one.
Reach == MayW /\ Quiet =>
  /\ \A q \in Outs : granted[q] /= None => ~Stranded(q)
  /\ \A n \in {"r2", "p", "m"} : Unshared \/ HeldCur(n) /= {}
\* No writer acting: the readers through M hold a current epoch (a junk freeze
\* harms only its own grantee).
MSideHeld == ~Writer /\ ~closed => \A n \in {"r2", "p", "m"} : Unshared \/ HeldCur(n) /= {}
====
