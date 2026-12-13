---- MODULE Unjudged ----
\* A commit a reader cannot judge yet: how long its pending copy and its entry
\* stay (spec/commits.md §4 Pending storage, spec/sync-judgement.md §1
\* Unjudged blobs; notes/pending.md).
\* A logger L stands by entry e of S (a minting) while its judgement needs it.
\* What e awaits at a receiver is, by `Kind`:
\*   "src":   record blob R, which L logs with e (a record, a chain's grant, a
\*            rotation, a page or list blob: anything a source serves);
\*   "local": an input no source serves (the clock past drift, an open or
\*            upgrade for a fault or parked part), arriving at each reader
\*            on its own (`Arrive`), eventually where `LocalFair`, else maybe
\*            never.
\* Readers r1 and r2 meet L and each other directly (every reader a source of
\* every other). L's need flips at most Flips times; between flips it logs or
\* drops e and R one at a time, in any order (an honest withdrawal: R may go
\* first). A receiver holding e without its input pends it ("pend"); once it
\* holds both it has applied e ("app") and from then on judges e and R as L
\* does (the converged judgement the other models check), fetching or
\* dropping them by `need`.
\*   Rule "keep":  a pending entry is kept.
\*   Rule "shown": dropped once no source shows e.
\*   Rule "pass":  dropped once a complete pass begun after it came ends still
\*                 pending: every shown entry is fetched within a pass, so for
\*                 "src" once no source shows R; for "local" at any time.
\*   Rule "now":   dropped at any time (no grace: the store never logs an
\*                 entry it cannot judge).
\* Hide: a reader's stream shows e only once it applied it (FALSE: today, every
\* entry its store holds).
\* Memo: after an unjudged drop, a reader does not fetch e again while
\*   "none": never; "shown": some source shows e (a blob row kept while shown);
\*   "ground": what e awaits is not to be had (no source shows R; the local
\*           input has not arrived): until what decides it moves;
\*   "both": some source shows e and what e awaits is not to be had (ends once
\*           nothing could bring e back);
\*   "copy": a carrier stands (`Carry`), keeping its pending copy ("copy"):
\*           what the copy awaits is fetched or arrives and applies it, as a
\*           pending one's.
\* Out: r1 may come to stand outdated at every source (a reader removed,
\* spec/sync-streams.md §4 Outdated members): its rows of what each source
\* shows then gain entries and lose none (`view`), and it fetches nothing
\* (served superseding entries alone); a complete pass ends still pending.
\*   "none": never; "once": and stays so; "back": and is whole again once,
\*   its rows then the sources' (a join from where it stood brings the
\*   deletions since).
\* Restarts: how often r1 may restart. Its rows and copies are durable; the
\* stance a source told it on a connection is not (store `STILL` rows are
\* in memory), so until a connection up tells it again (`Tell`) its rows
\* read as a whole source's.
\* Carry: what carries a copy (Memo "copy"):
\*   "rows":     its rows show e;
\*   "followed": a source it does not know serves it outdated shows e (built);
\*   "supply":   ... and that source also shows what e awaits ("src" only:
\*               no source supplies a local input).
\* Hostile: a source H that never withdraws, showing "e" (e alone) or "eR"
\* (e and R), or "none". Its showing is ground like L's: what a reader keeps
\* for it is H's choice, within H's bounds (issues/resource-limits.md).
\* Part: e's parts carried separately (spec/commits.md §4 Pending storage,
\* Outside the node closure), its blob held while any part of it is:
\*   "none": e is one part, as above;
\*   "also": e also holds part B on a thing T outside each reader's node
\*           closure whose minting the reader holds: B has no carrier, so it
\*           leaves at any time while it waits (any grace, the built one
\*           included), its blob staying for e's other part; T may enter a
\*           reader's closure (`Enter`, eventually where `EnterFair`), which
\*           applies a waiting B and pulls T's unit anew, bringing B again;
\*   "only": B is the only part of e the reader holds (Kind "local": its
\*           input is T entering): the copy has no carrier.
EXTENDS Naturals

CONSTANTS Rule, Hide, Memo, Flips, Out, Carry, Kind, LocalFair, Hostile, Restarts, Part, EnterFair

Readers == {"r1", "r2"}

\* What L logs.
Items == IF Kind = "src" THEN {"e", "R"} ELSE {"e"}

HShow == CASE Hostile = "e"  -> {"e"}
           [] Hostile = "eR" -> {"e", "R"}
           [] OTHER          -> {}

VARIABLES need, flips, lshow, know, hE, hR, memo, out, outs, view, inp, told, rs, bk, tin
vars == <<need, flips, lshow, know, hE, hR, memo, out, outs, view, inp, told, rs, bk, tin>>

Show(r) ==
  (IF hE[r] /\ (know[r] = "app" \/ ~Hide) THEN {"e"} ELSE {})
  \cup (IF hR[r] THEN {"R"} ELSE {})

\* What the sources show r now.
Live(r, x) == x \in lshow \/ x \in HShow \/ \E o \in Readers \ {r} : x \in Show(o)

\* What r's rows say the sources show.
Shown(r, x) == IF r = "r1" /\ out THEN x \in view ELSE Live(r, x)

\* Whether r knows every source serves it outdated (told on a connection up).
KnowsOut(r) == r = "r1" /\ out /\ told

\* Whether what e awaits is in hand at r.
Ready(r) == IF Kind = "src" THEN hR[r] ELSE inp[r]

\* Whether a copy of e is kept at r.
Carried(r) ==
  /\ Part # "only"
  /\ Shown(r, "e")
  /\ Carry = "rows" \/ ~KnowsOut(r)
  /\ Carry = "supply" => Kind = "src" /\ Shown(r, "R")

\* What e awaits is not to be had at r yet.
Awaited(r) == IF Kind = "src" THEN ~Shown(r, "R") ELSE ~inp[r]

MemoHolds(r) ==
  CASE Memo = "shown"  -> Shown(r, "e")
    [] Memo = "ground" -> Awaited(r)
    [] Memo = "both"   -> Shown(r, "e") /\ Awaited(r)
    [] OTHER           -> FALSE

Init ==
  /\ need = TRUE
  /\ flips = 0
  /\ lshow = {}
  /\ know = [r \in Readers |-> "none"]
  /\ hE = [r \in Readers |-> FALSE]
  /\ hR = [r \in Readers |-> FALSE]
  /\ memo = [r \in Readers |-> FALSE]
  /\ out = FALSE
  /\ outs = 0
  /\ view = {}
  /\ inp = [r \in Readers |-> FALSE]
  /\ told = FALSE
  /\ rs = 0
  /\ bk = [r \in Readers |-> "none"]
  /\ tin = [r \in Readers |-> FALSE]

Flip ==
  /\ flips < Flips
  /\ need' = ~need
  /\ flips' = flips + 1
  /\ UNCHANGED <<lshow, know, hE, hR, memo, out, outs, view, inp, told, rs, bk, tin>>

\* L logs or drops one of what it logs as its need says.
LSet(x) ==
  /\ x \in Items
  /\ (need /\ x \notin lshow) \/ (~need /\ x \in lshow)
  /\ lshow' = IF need THEN lshow \cup {x} ELSE lshow \ {x}
  /\ UNCHANGED <<need, flips, know, hE, hR, memo, out, outs, view, inp, told, rs, bk, tin>>

\* r1 comes to stand outdated: its rows stand as they are; it is told so.
Outdate ==
  /\ Out # "none"
  /\ outs = 0
  /\ out' = TRUE
  /\ outs' = 1
  /\ told' = TRUE
  /\ view' = {x \in {"e", "R"} : Live("r1", x)}
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, memo, inp, rs, bk, tin>>

\* An entry an outdated r1 is served comes into its rows; none leaves.
SeeAdd(x) ==
  /\ out
  /\ x \notin view
  /\ Live("r1", x)
  /\ view' = view \cup {x}
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, memo, out, outs, inp, told, rs, bk, tin>>

\* Whole again: its rows are the sources' once more.
Whole ==
  /\ Out = "back"
  /\ out
  /\ out' = FALSE
  /\ outs' = 2
  /\ view' = {}
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, memo, inp, told, rs, bk, tin>>

\* r1 restarts: the stance told on its connections is lost.
Restart ==
  /\ rs < Restarts
  /\ rs' = rs + 1
  /\ told' = FALSE
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, memo, out, outs, view, inp, bk, tin>>

\* A connection up tells an outdated r1 so again.
Tell ==
  /\ out
  /\ ~told
  /\ told' = TRUE
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, memo, out, outs, view, inp, rs, bk, tin>>

Served(r) == ~(r = "r1" /\ out)

WantE(r) ==
  CASE know[r] = "app"  -> need
    [] know[r] = "copy" -> FALSE
    [] OTHER            -> ~memo[r]

FetchE(r) ==
  /\ Served(r)
  /\ ~hE[r]
  /\ Shown(r, "e")
  /\ WantE(r)
  /\ hE' = [hE EXCEPT ![r] = TRUE]
  /\ know' = [know EXCEPT ![r] = IF know[r] = "app" \/ Ready(r) THEN "app" ELSE "pend"]
  /\ bk' = IF Part = "also" THEN [bk EXCEPT ![r] = IF bk[r] = "app" \/ tin[r] THEN "app" ELSE "wait"] ELSE bk
  /\ UNCHANGED <<need, flips, lshow, hR, memo, out, outs, view, inp, told, rs, tin>>

\* R is wanted while e awaits it, or by the judgement once e applied.
FetchR(r) ==
  /\ Kind = "src"
  /\ Served(r)
  /\ ~hR[r]
  /\ Shown(r, "R")
  /\ know[r] \in {"pend", "copy"} \/ (know[r] = "app" /\ need)
  /\ hR' = [hR EXCEPT ![r] = TRUE]
  /\ know' = [know EXCEPT ![r] = "app"]
  /\ UNCHANGED <<need, flips, lshow, hE, memo, out, outs, view, inp, told, rs, bk, tin>>

\* A local input reaches r: what pends or is kept as a copy applies.
Arrive(r) ==
  /\ Kind = "local"
  /\ ~inp[r]
  /\ inp' = [inp EXCEPT ![r] = TRUE]
  /\ know' = [know EXCEPT ![r] = IF know[r] \in {"pend", "copy"} THEN "app" ELSE know[r]]
  /\ UNCHANGED <<need, flips, lshow, hE, hR, memo, out, outs, view, told, rs, bk, tin>>

\* An applied reader drops what its judgement no longer needs.
JudgedDrop(r) ==
  /\ know[r] = "app"
  /\ ~need
  /\ hE[r] \/ hR[r]
  /\ \/ hE' = [hE EXCEPT ![r] = FALSE] /\ UNCHANGED hR
     \/ hR' = [hR EXCEPT ![r] = FALSE] /\ UNCHANGED hE
  /\ UNCHANGED <<need, flips, lshow, know, memo, out, outs, view, inp, told, rs, bk, tin>>

\* The rule under test: a pending entry leaves; its pending commit counts as
\* never received but for a copy a carrier keeps.
UnjudgedDrop(r) ==
  /\ know[r] = "pend"
  \* pending whole: B applied makes e held, its entry judged as any
  /\ bk[r] # "app"
  /\ CASE Rule = "shown" -> ~Shown(r, "e")
       [] Rule = "pass"  -> Kind = "local" \/ ~Shown(r, "R") \/ ~Served(r)
       [] Rule = "now"   -> TRUE
       [] OTHER          -> FALSE
  /\ know' = [know EXCEPT ![r] = IF Memo = "copy" /\ Carried(r) THEN "copy" ELSE "none"]
  /\ hE' = [hE EXCEPT ![r] = FALSE]
  /\ memo' = [memo EXCEPT ![r] = Memo \notin {"none", "copy"}]
  \* a kept copy keeps e's carried part alone
  /\ bk' = [bk EXCEPT ![r] = "none"]
  /\ UNCHANGED <<need, flips, lshow, hR, out, outs, view, inp, told, rs, tin>>

\* A kept copy goes once nothing carries it.
CopyGone(r) ==
  /\ know[r] = "copy"
  /\ ~Carried(r)
  /\ know' = [know EXCEPT ![r] = "none"]
  /\ UNCHANGED <<need, flips, lshow, hE, hR, memo, out, outs, view, inp, told, rs, bk, tin>>

Forget(r) ==
  /\ memo[r]
  /\ ~MemoHolds(r)
  /\ memo' = [memo EXCEPT ![r] = FALSE]
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, out, outs, view, inp, told, rs, bk, tin>>

\* Part "also": B, carried by nothing while it waits, leaves; e's blob stays.
PartDrop(r) ==
  /\ Part = "also"
  /\ bk[r] = "wait"
  /\ bk' = [bk EXCEPT ![r] = "none"]
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, memo, out, outs, view, inp, told, rs, tin>>

\* T enters r's node closure: a waiting B applies.
Enter(r) ==
  /\ Part = "also"
  /\ ~tin[r]
  /\ tin' = [tin EXCEPT ![r] = TRUE]
  /\ bk' = [bk EXCEPT ![r] = IF bk[r] = "wait" THEN "app" ELSE bk[r]]
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, memo, out, outs, view, inp, told, rs>>

\* T entered: T's unit pulled anew brings B of a known e again (e itself unknown, FetchE
\* brings it whole), unless dropped as judged while that stands.
FetchB(r) ==
  /\ Part = "also"
  /\ Served(r)
  /\ tin[r]
  /\ bk[r] = "none" \/ (bk[r] = "gone" /\ need)
  /\ Shown(r, "e")
  /\ know[r] \in {"pend", "copy"} \/ (know[r] = "app" /\ hE[r] /\ need)
  /\ bk' = [bk EXCEPT ![r] = "app"]
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, memo, out, outs, view, inp, told, rs, tin>>

\* An applied B is judged as L judges it; the drop stands while its reason does ("gone").
JudgedDropB(r) ==
  /\ bk[r] = "app"
  /\ ~need
  /\ bk' = [bk EXCEPT ![r] = "gone"]
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, memo, out, outs, view, inp, told, rs, tin>>

Next ==
  \/ Flip
  \/ \E x \in {"e", "R"} : LSet(x) \/ SeeAdd(x)
  \/ Outdate \/ Whole \/ Restart \/ Tell
  \/ \E r \in Readers : FetchE(r) \/ FetchR(r) \/ Arrive(r) \/ JudgedDrop(r) \/ UnjudgedDrop(r) \/ Forget(r) \/ CopyGone(r)
  \/ \E r \in Readers : PartDrop(r) \/ Enter(r) \/ FetchB(r) \/ JudgedDropB(r)

Fairness ==
  /\ \A x \in {"e", "R"} : WF_vars(LSet(x))
  /\ WF_vars(Whole) /\ WF_vars(Tell)
  /\ \A r \in Readers : WF_vars(FetchE(r)) /\ WF_vars(FetchR(r)) /\ WF_vars(JudgedDrop(r))
                        /\ WF_vars(UnjudgedDrop(r)) /\ WF_vars(Forget(r)) /\ WF_vars(CopyGone(r))
  /\ LocalFair => \A r \in Readers : WF_vars(Arrive(r))
  /\ \A r \in Readers : WF_vars(PartDrop(r)) /\ WF_vars(FetchB(r)) /\ WF_vars(JudgedDropB(r))
  /\ EnterFair => \A r \in Readers : WF_vars(Enter(r))

Spec == Init /\ [][Next]_vars /\ Fairness

\* Each reader served whole, holding what e awaits or able to fetch it, comes to
\* hold e exactly while L needs it: nothing L stands by is left unfetched (or
\* dropped for good), nothing L withdrew is kept for good.
\* Part "also": each reader served whole that T entered holds B exactly while L needs it.
Agree == <>[](\A r \in Readers :
                 /\ (Served(r) /\ (Kind = "src" \/ inp[r])) => hE[r] = need
                 /\ (Served(r) /\ tin[r]) => ((bk[r] = "app") = need))

\* No reader keeps e pending for good, nor a copy of it.
Settles == <>[](\A r \in Readers : know[r] \notin {"pend", "copy"})

\* The rule: in the end a reader keeps e unjudged (pending or as a copy) only
\* while a source standing by it (L, or H) shows it: readers' own unjudged
\* holdings ground nothing.
Grounded == <>[](\A r \in Readers : (know[r] \in {"pend", "copy"} \/ bk[r] = "wait") => "e" \in lshow \cup HShow)

\* No storm: in the end no reader fetches or drops e.
Quiet == <>[][\A r \in Readers : hE'[r] = hE[r] /\ bk'[r] = bk[r]]_vars
====
