---- MODULE Converge ----
\* Re-judgement over standing offers (notes/convergence-design.md).
\* Two readers r1, r2 meet only through a store s that keeps the unit unread:
\* it takes what readers give it and deletes only on a writer's Delete, never
\* for invalidity. One body b (r1 wrote it) and two judgement inputs, which an
\* outside node (their writer) hands each reader, and logs at s, once each, in
\* any order.
\*   Face "flip":  L (a lowering) makes b invalid unless V (voiding L) is held;
\*                 V gives nothing while L is not held (LetGo: it is let go).
\*   Face "cover": C (a replacer's cover) covers b unless P (a purge of the
\*                 replacer) is held; a reader judging b covered drops it and
\*                 deletes it at s once C is there.
\* RowRule "shown": a reader remembers every entry a stream showed it while s
\* still offers it (the proposal); "taken": only entries it took (today's
\* "keeps knowing the entries of a dropped body"). ForgetLetGo: a let-go role
\* commit is forgotten with its row (today's spec/permissions.md §5.1 keep rule).
\* CoverRecord: a body dropped under C stays covered while C is held, purged
\* replacer or not (today's spec/history.md §5, spec/permissions.md §5.2).
\* RelogOnce: a reader logs b at s at most twice while b is absent there (the
\* logged-again-once bound, spec/sync-judgement.md §4, made lenient; FALSE:
\* unbounded). InputsFirst: a Delete waits while s shows an input the deleter
\* lacks (Role entries first, extended to every input the verdict reads).
\* GroundInputs: any change of a reader's held inputs is a change of ground,
\* allowing it one more logging again (today: only a held part falling).
\* Budget: a reader may fail to keep a row of an entry it does not hold (past
\* its peer budget), once, while its stream moves on. MarkLost: a row not kept
\* marks the source, and the next change of the reader's held inputs pulls it
\* again from the start (as a Full mark).
EXTENDS FiniteSets, Naturals

CONSTANTS Face, RowRule, LetGo, ForgetLetGo, CoverRecord, RelogOnce, InputsFirst,
          GroundInputs, Budget, MarkLost

Readers == {"r1", "r2"}
Inputs == IF Face = "flip" THEN {"L", "V"} ELSE {"C", "P"}
Commits == {"b"} \cup Inputs

VARIABLES held, took, seen, slog, given, sgiven, dropped, logs, lost, mark
vars == <<held, took, seen, slog, given, sgiven, dropped, logs, lost, mark>>
budvars == <<lost, mark>>

\* The one judgement: does reader r, holding h, want c? A pure function of what
\* it holds (and, under CoverRecord only, of its record of a past drop).
Want(r, h, c) ==
  CASE c = "b" /\ Face = "flip"  -> ~("L" \in h /\ "V" \notin h)
    [] c = "b" /\ CoverRecord /\ dropped[r] -> "C" \notin h
    [] c = "b"                   -> ~("C" \in h /\ "P" \notin h)
    [] c = "V"                   -> ~LetGo \/ "L" \in h
    [] OTHER                     -> TRUE

Prune(r, h) == {c \in h : Want(r, h, c)}

\* Reader r comes to hold Prune(r, h): drops what it no longer wants.
Settle(r, h) ==
  LET k == Prune(r, h) IN
  /\ held' = [held EXCEPT ![r] = k]
  /\ took' = [took EXCEPT ![r] = took[r] \cup k]
  /\ dropped' = [dropped EXCEPT ![r] =
       IF "b" \in k THEN FALSE ELSE dropped[r] \/ ("b" \in h)]
  /\ logs' = [logs EXCEPT ![r] =
       IF GroundInputs /\ logs[r] >= 2 /\ k \cap Inputs # held[r] \cap Inputs
       THEN 1 ELSE logs[r]]

Row(r, e) ==
  /\ e \in seen[r]
  /\ (RowRule = "shown" \/ e \in took[r])
  /\ e \notin lost[r]
  /\ ~(ForgetLetGo /\ e = "V" /\ e \notin held[r])

Init ==
  /\ held = [r \in Readers |-> IF r = "r1" THEN {"b"} ELSE {}]
  /\ took = held
  /\ seen = [r \in Readers |-> {}]
  /\ slog = {}
  /\ given = [r \in Readers |-> {}]
  /\ sgiven = {}
  /\ dropped = [r \in Readers |-> FALSE]
  /\ logs = [r \in Readers |-> 0]
  /\ lost = [r \in Readers |-> {}]
  /\ mark = [r \in Readers |-> <<FALSE, {}>>]

\* The outside node hands r an input, once.
Inject(r, c) ==
  /\ c \in Inputs \ given[r]
  /\ given' = [given EXCEPT ![r] = given[r] \cup {c}]
  /\ Settle(r, held[r] \cup {c})
  /\ UNCHANGED <<seen, slog, sgiven>>
  /\ UNCHANGED budvars

\* The outside node logs an input at s, once.
Log(c) ==
  /\ c \in Inputs \ sgiven
  /\ sgiven' = sgiven \cup {c}
  /\ slog' = slog \cup {c}
  /\ UNCHANGED <<held, took, seen, given, dropped, logs>>
  /\ UNCHANGED budvars

\* r gives s what it holds (everything held is wanted: its must-hold), b at
\* most twice under RelogOnce.
Pushable(r) ==
  IF RelogOnce /\ logs[r] >= 2 THEN held[r] \ {"b"} ELSE held[r]
Push(r) ==
  /\ ~(Pushable(r) \subseteq slog)
  /\ slog' = slog \cup Pushable(r)
  /\ logs' = [logs EXCEPT ![r] =
       IF RelogOnce /\ "b" \in Pushable(r) \ slog THEN logs[r] + 1 ELSE logs[r]]
  /\ UNCHANGED <<held, took, seen, given, sgiven, dropped>>
  /\ UNCHANGED budvars

\* r's stream from s shows what it has not shown; r takes what it wants.
Pull(r) ==
  /\ ~(slog \subseteq seen[r])
  /\ seen' = [seen EXCEPT ![r] = seen[r] \cup slog]
  /\ Settle(r, held[r] \cup (slog \ seen[r]))
  /\ UNCHANGED <<slog, given, sgiven>>
  /\ UNCHANGED budvars

\* r fetches a wanted entry it lacks from s, by a remembered offer.
Fetch(r, e) ==
  /\ e \in slog
  /\ e \notin held[r]
  /\ Row(r, e)
  /\ Want(r, held[r], e)
  /\ Settle(r, held[r] \cup {e})
  /\ UNCHANGED <<seen, slog, given, sgiven>>
  /\ UNCHANGED budvars

\* A reader judging b covered deletes it at s once the cover is there. A body
\* logged again later is a new entry (a fresh encryption): every stream shows it.
Delete(r) ==
  /\ Face = "cover"
  /\ "b" \in slog
  /\ "C" \in slog
  /\ "C" \in held[r] /\ "P" \notin held[r]
  /\ (InputsFirst => slog \cap Inputs \subseteq held[r])
  /\ slog' = slog \ {"b"}
  /\ seen' = [x \in Readers |-> seen[x] \ {"b"}]
  /\ UNCHANGED <<held, took, given, sgiven, dropped, logs>>
  /\ UNCHANGED budvars

\* r keeps no row of e, an entry it declined, past its budget (once). A
\* wanted entry is owed by the stream until taken, never a row past budget.
LoseRow(r, e) ==
  /\ Budget
  /\ lost[r] = {} /\ ~mark[r][1]
  /\ e \in seen[r] \ held[r]
  /\ ~Want(r, held[r], e)
  /\ lost' = [lost EXCEPT ![r] = {e}]
  /\ mark' = [mark EXCEPT ![r] = <<MarkLost, held[r] \cap Inputs>>]
  /\ UNCHANGED <<held, took, seen, slog, given, sgiven, dropped, logs>>

\* A marked source is pulled from the start once r's held inputs moved.
Relist(r) ==
  /\ mark[r][1]
  /\ held[r] \cap Inputs # mark[r][2]
  /\ lost' = [lost EXCEPT ![r] = {}]
  /\ mark' = [mark EXCEPT ![r] = <<FALSE, {}>>]
  /\ UNCHANGED <<held, took, seen, slog, given, sgiven, dropped, logs>>

Next ==
  \/ \E r \in Readers, c \in Inputs : Inject(r, c)
  \/ \E c \in Inputs : Log(c)
  \/ \E r \in Readers : Push(r) \/ Pull(r) \/ Delete(r)
  \/ \E r \in Readers, e \in Commits : Fetch(r, e) \/ LoseRow(r, e)
  \/ \E r \in Readers : Relist(r)

Fairness ==
  /\ \A r \in Readers, c \in Inputs : WF_vars(Inject(r, c))
  /\ \A c \in Inputs : WF_vars(Log(c))
  /\ \A r \in Readers : WF_vars(Push(r)) /\ WF_vars(Pull(r)) /\ WF_vars(Delete(r))
  /\ \A r \in Readers, e \in Commits : WF_vars(Fetch(r, e))
  /\ \A r \in Readers : WF_vars(Relist(r))

Spec == Init /\ [][Next]_vars /\ Fairness

\* Convergence: the readers come to hold alike, whatever order inputs arrived in.
Agree == <>[](held["r1"] = held["r2"])
====
