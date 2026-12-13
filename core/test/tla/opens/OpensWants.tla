----------------------------- MODULE OpensWants -----------------------------
(* What a thing wanted no more owes a record (spec/sync-opens.md §4 Wanted).
   An asker A and a peer B of one record. A's held-set log holds an entry per
   wanted thing at the position it came to be wanted; A's record keeps how far
   the log was told (wat). B's record keeps A's asks until it answers them.
   A names a change on the connection as it makes it; a connection may be lost
   with all in flight, and a record's write of an answer read may be lost with
   it (a crash before the step's end). At a take A names what the record was
   not told.
   Rule, what a thing wanted no more owes:
     "pos":   the log's end moves when a wanted thing leaves it, noted (unw);
              a record told only up to a position below it is named every
              wanted thing whole, B dropping every other ask; the answer to a
              Wants naming a thing wanted no more tells the record up to there;
     "none":  it is named wanted no more on the connection up, and no more;
     "away":  as "pos", but the position is noted only with no connection up
              (one named wanted no more on a connection counts as told);
     "always": every take names the wanted things whole.
   Good, at rest on a connection: B holds no ask of a thing A does not want,
   and each thing A wants B holds an ask of or has answered.
   Cheap: a take names a thing wanted only where the record cannot know B was
   told of it. *)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS Things, MaxEnd, MaxLoss, Rule

VARIABLES wanted,        \* the things A wants
          at,            \* per wanted thing its log position
          end, unw,      \* the log's end; where a wanted thing last left it
          wat,           \* A's record: the log position B was told up to
          asks, fnd,     \* B's record: A's asks; ghost: what B answered since A came to want it
          up, toB, toA,  \* the connection, and what is in flight on it
          sure,          \* ghost: the things A read an answer to its naming of, still wanted
          losses

vars == <<wanted, at, end, unw, wat, asks, fnd, up, toB, toA, sure, losses>>

Init == /\ wanted = {} /\ at = [t \in Things |-> 0] /\ end = 0 /\ unw = 0 /\ wat = 0
        /\ asks = {} /\ fnd = {} /\ up = TRUE /\ toB = <<>> /\ toA = <<>> /\ sure = {} /\ losses = 0

\* a Wants: whole (in place of every ask before), the things wanted, those wanted no more,
\* and how far its answer tells the record
Wants(w, on, off, upto) == [whole |-> w, on |-> on, off |-> off, upto |-> upto]

Want == \E t \in Things \ wanted :
          /\ end < MaxEnd /\ end' = end + 1
          /\ wanted' = wanted \cup {t} /\ at' = [at EXCEPT ![t] = end + 1]
          /\ fnd' = fnd \ {t}
          /\ toB' = IF up THEN Append(toB, Wants(FALSE, {t}, {}, end + 1)) ELSE toB
          /\ UNCHANGED <<unw, wat, asks, up, toA, sure, losses>>
Unwant == \E t \in wanted :
          /\ end < MaxEnd
          /\ wanted' = wanted \ {t} /\ at' = [at EXCEPT ![t] = 0] /\ sure' = sure \ {t}
          /\ end' = IF Rule = "none" THEN end ELSE end + 1
          /\ unw' = IF Rule = "pos" \/ (Rule = "away" /\ ~up) THEN end + 1 ELSE unw
          /\ toB' = IF up THEN Append(toB, Wants(FALSE, {}, {t}, IF Rule = "none" THEN 0 ELSE end + 1)) ELSE toB
          /\ UNCHANGED <<wat, asks, fnd, up, toA, losses>>
\* the connection is lost with all in flight; the next takes the record
Loss == /\ up /\ losses < MaxLoss /\ losses' = losses + 1
        /\ up' = FALSE /\ toB' = <<>> /\ toA' = <<>>
        /\ UNCHANGED <<wanted, at, end, unw, wat, asks, fnd, sure>>
Take == /\ ~up /\ up' = TRUE /\ toA' = <<>>
        /\ LET whole == Rule = "always" \/ (Rule \in {"pos", "away"} /\ wat < unw)
               on == IF whole THEN wanted ELSE {t \in wanted : at[t] > wat}
           IN  toB' = IF whole \/ on # {} THEN <<Wants(whole, on, {}, end)>> ELSE <<>>
        /\ UNCHANGED <<wanted, at, end, unw, wat, asks, fnd, sure, losses>>
\* B answers an ask once it can, and the ask goes
Find == \E t \in asks : /\ asks' = asks \ {t} /\ fnd' = fnd \cup {t}
                        /\ UNCHANGED <<wanted, at, end, unw, wat, up, toB, toA, sure, losses>>
Env == Want \/ Unwant \/ Loss \/ Find

RecvB == /\ up /\ toB # <<>> /\ toB' = Tail(toB)
         /\ LET m == Head(toB) IN
            /\ asks' = ((IF m.whole THEN {} ELSE asks) \cup m.on) \ m.off
            /\ toA' = Append(toA, [upto |-> m.upto, on |-> m.on])
         /\ UNCHANGED <<wanted, at, end, unw, wat, fnd, up, sure, losses>>
\* the answer read; the record's write of it may be lost with the step (wat stays)
RecvA == /\ up /\ toA # <<>> /\ toA' = Tail(toA)
         /\ LET m == Head(toA) IN
            \/ /\ wat' = IF m.upto > wat THEN m.upto ELSE wat
               /\ sure' = sure \cup {t \in m.on \cap wanted : at[t] <= m.upto}   \* the entry named is the one it holds
            \/ UNCHANGED <<wat, sure>>
         /\ UNCHANGED <<wanted, at, end, unw, asks, fnd, up, toB, losses>>
Proto == Take \/ RecvB \/ RecvA
Next == Env \/ Proto
Spec == Init /\ [][Next]_vars /\ WF_vars(Proto)

Quiet == up /\ toB = <<>> /\ toA = <<>>
Good == Quiet => /\ asks \subseteq wanted
                 /\ wanted \subseteq asks \cup fnd
\* a take names a wanted thing A read an answer to its naming of only in a whole naming owed:
\* a thing left the log since the record was told
Cheap == [][~up /\ up' /\ toB' # <<>> /\ (toB'[1].on \cap sure) # {} => wat < unw]_vars
=============================================================================
