---- MODULE Incarnation ----
\* The incarnation rule (notes/convergence-design.md, Incarnations): a stored
\* position, a row and an acknowledged statement count only against the
\* incarnation of the record, unit log and class they were taken under; a
\* mismatch states or pulls from the start. Server A, requester B, one unit S.
\*   Face "record": B names S (versions 1..2) and A acknowledges, writing it to
\*     its record. A is restored from a backup taken at any instant (the world
\*     where no cursor is in play: nothing of S logged at A). B holds the
\*     record position (incarnation, position) of A's latest acknowledgement
\*     and names it at Resume; one naming no position of A's record makes B
\*     state every statement again (built as the record lost: the next
\*     connection is a first contact, which states everything). Tag "inc": a record draws a new
\*     incarnation at its first write after a start, recording where the one
\*     before ended (as the node log's cursor, spec/sync-streams.md §3);
\*     "counter": a plain write counter; "none": no check (today's detection
\*     by a cursor, with none in play). A also writes its record for other
\*     reasons (Other), and restarts.
\*   Face "unit": A shows S's entries; B's view (rows and the source's head,
\*     spec/sync-judgement.md §4 `known`) is built from A's log after its
\*     stored position. A drops S, its log forgetting S's events with no
\*     deletion (a shred), and keeps it again with any part of it.
\*     UnitInInc: A names S's log incarnation, new at each keep, and a
\*     position taken under another lists from the start (built as a began
\*     event, logged at each keep, read past the position).
\*   Face "class": B joins as a stub (served role entries alone) and widens
\*     to reader. ClassInInc: the class is part of what a position counts
\*     against.
EXTENDS Naturals, FiniteSets

CONSTANTS Face, Tag, UnitInInc, ClassInInc

Entries == {"r", "d"}   \* r: a role entry, d: any other
Shows(cls, es) == IF cls = "stub" THEN es \cap {"r"} ELSE es

VARIABLES
  \* face record
  bname, backed, btag, arec, apos, ainc, aends, astarted, nextinc, bak,
  restores, others, restarts, conn, restated, drops,
  \* faces unit and class
  ash, lpos, aend, uinc, bview, bpos, bkey, bclass, shreds
vars == <<bname, backed, btag, arec, apos, ainc, aends, astarted, nextinc, bak,
          restores, others, restarts, conn, restated, drops,
          ash, lpos, aend, uinc, bview, bpos, bkey, bclass, shreds>>
recvars == <<bname, backed, btag, arec, apos, ainc, aends, astarted, nextinc, bak,
             restores, others, restarts, conn, restated, drops>>
unitvars == <<ash, lpos, aend, uinc, bview, bpos, bkey, bclass, shreds>>

\* ---- face record ----
\* A's record state, as a backup copies it.
ARec == [rec |-> arec, pos |-> apos, inc |-> ainc, ends |-> aends]

\* Does tag t name a position of A's record?
Names(t) ==
  CASE Tag = "none"    -> TRUE
    [] Tag = "counter" -> t[2] <= apos
    [] OTHER           -> \/ t[1] = ainc /\ t[2] <= apos
                          \/ \E e \in aends : e[1] = t[1] /\ t[2] <= e[2]

\* A durable write to A's record: a new incarnation at the first after a start.
Write(newrec) ==
  /\ arec' = newrec
  /\ IF astarted /\ Tag = "inc"
     THEN /\ ainc' = nextinc /\ nextinc' = nextinc + 1
          /\ aends' = aends \cup {<<ainc, apos>>}
     ELSE UNCHANGED <<ainc, nextinc, aends>>
  /\ apos' = apos + 1
  /\ astarted' = FALSE

\* B names a new version of its statement (twice at most).
Rename ==
  /\ Face = "record"
  /\ bname < 2
  /\ bname' = bname + 1
  /\ UNCHANGED unitvars
  /\ UNCHANGED <<restated, drops, backed, btag, arec, apos, ainc, aends, astarted, nextinc, bak,
                 restores, others, restarts, conn>>

Resume ==
  /\ Face = "record"
  /\ ~conn
  /\ conn' = TRUE
  /\ IF Names(btag) THEN UNCHANGED <<backed, restated>>
     ELSE backed' = 0 /\ restated' = TRUE
  /\ UNCHANGED unitvars
  /\ UNCHANGED <<drops, bname, btag, arec, apos, ainc, aends, astarted, nextinc, bak,
                 restores, others, restarts>>

\* B states a change not acknowledged; A writes it and answers with its
\* record position.
State ==
  /\ Face = "record"
  /\ conn
  /\ bname # backed
  /\ Write(bname)
  /\ backed' = bname
  /\ btag' = <<ainc', apos'>>
  /\ UNCHANGED unitvars
  /\ UNCHANGED <<restated, drops, bname, bak, restores, others, restarts, conn>>

\* A writes its record for something else.
Other ==
  /\ Face = "record"
  /\ others < 1
  /\ others' = others + 1
  /\ Write(arec)
  /\ UNCHANGED unitvars
  /\ UNCHANGED <<restated, drops, bname, backed, btag, bak, restores, restarts, conn>>

Backup ==
  /\ Face = "record"
  /\ restores = 0
  /\ bak' = ARec
  /\ UNCHANGED unitvars
  /\ UNCHANGED <<restated, drops, bname, backed, btag, arec, apos, ainc, aends, astarted, nextinc,
                 restores, others, restarts, conn>>

Restore ==
  /\ Face = "record"
  /\ restores = 0
  /\ restores' = 1
  /\ arec' = bak.rec /\ apos' = bak.pos /\ ainc' = bak.inc /\ aends' = bak.ends
  /\ astarted' = TRUE
  /\ conn' = FALSE
  /\ UNCHANGED unitvars
  /\ UNCHANGED <<restated, drops, bname, backed, btag, nextinc, bak, others, restarts>>

Restart ==
  /\ Face = "record"
  /\ restarts < 1
  /\ restarts' = restarts + 1
  /\ astarted' = TRUE
  /\ conn' = FALSE
  /\ UNCHANGED unitvars
  /\ UNCHANGED <<restated, drops, bname, backed, btag, arec, apos, ainc, aends, nextinc, bak,
                 restores, others>>

Drop ==
  /\ Face = "record"
  /\ conn /\ drops < 1
  /\ conn' = FALSE /\ drops' = drops + 1
  /\ UNCHANGED unitvars
  /\ UNCHANGED <<restated, bname, backed, btag, arec, apos, ainc, aends, astarted, nextinc,
                 bak, restores, others, restarts>>

\* ---- faces unit and class ----
Key == <<IF UnitInInc THEN uinc ELSE 0, IF ClassInInc THEN bclass ELSE "any">>

\* B pulls S from A: from its stored position under the same key, else from
\* the start (the listing replaces what B counts A showing).
Pull ==
  /\ Face \in {"unit", "class"}
  /\ IF bkey = Key
     THEN bview' = bview \cup Shows(bclass, {e \in ash : lpos[e] > bpos})
     ELSE bview' = Shows(bclass, ash)
  /\ bpos' = aend
  /\ bkey' = Key
  /\ bview' # bview \/ bpos' # bpos \/ bkey' # bkey
  /\ UNCHANGED recvars
  /\ UNCHANGED <<ash, lpos, aend, uinc, bclass, shreds>>

\* A drops S: its log forgets S's events, logging no deletion.
Shred ==
  /\ Face = "unit"
  /\ shreds = 0
  /\ ash # {}
  /\ shreds' = 1
  /\ ash' = {}
  /\ lpos' = [e \in Entries |-> 0]
  /\ UNCHANGED recvars
  /\ UNCHANGED <<aend, uinc, bview, bpos, bkey, bclass>>

\* A keeps S again with part of it, logged anew in a new unit-log incarnation.
KeepAgain(part) ==
  /\ Face = "unit"
  /\ shreds = 1 /\ ash = {} /\ part # {}
  /\ ash' = part
  /\ lpos' = [e \in Entries |-> IF e \in part THEN aend + 1 ELSE 0]
  /\ aend' = aend + 1
  /\ uinc' = uinc + 1
  /\ shreds' = 2
  /\ UNCHANGED recvars
  /\ UNCHANGED <<bview, bpos, bkey, bclass>>

Widen ==
  /\ Face = "class"
  /\ bclass = "stub"
  /\ bclass' = "reader"
  /\ UNCHANGED recvars
  /\ UNCHANGED <<ash, lpos, aend, uinc, bview, bpos, bkey, shreds>>

Init ==
  /\ bname = 0 /\ backed = 0 /\ btag = <<0, 0>>
  /\ arec = 0 /\ apos = 0 /\ ainc = 0 /\ aends = {} /\ astarted = FALSE
  /\ nextinc = 1 /\ bak = [rec |-> 0, pos |-> 0, inc |-> 0, ends |-> {}]
  /\ restores = 0 /\ others = 0 /\ restarts = 0 /\ conn = FALSE /\ restated = FALSE /\ drops = 0
  /\ ash = Entries /\ lpos = [e \in Entries |-> IF e = "r" THEN 1 ELSE 2]
  /\ aend = 2 /\ uinc = 0 /\ bview = {} /\ bpos = 0
  /\ bclass = (IF Face = "class" THEN "stub" ELSE "reader")
  /\ bkey = <<0, IF ClassInInc THEN bclass ELSE "any">>
  /\ shreds = 0

Next ==
  \/ Rename \/ Resume \/ State \/ Other \/ Backup \/ Restore \/ Restart \/ Drop
  \/ Pull \/ Shred \/ Widen
  \/ \E part \in SUBSET Entries : KeepAgain(part)

Spec == Init /\ [][Next]_vars /\ WF_vars(Resume) /\ WF_vars(State) /\ WF_vars(Pull)
        /\ WF_vars(Widen) /\ WF_vars(\E part \in SUBSET Entries : KeepAgain(part))

\* Convergence of what each side counts the other as stating or showing.
Agree ==
  IF Face = "record" THEN <>[](arec = bname)
  ELSE <>[](bview = Shows(bclass, ash))

\* Only a restore makes B state again from the start (a restart never does).
Cheap == restated => restores = 1
====
