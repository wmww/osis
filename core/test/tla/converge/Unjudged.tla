---- MODULE Unjudged ----
\* An entry a reader cannot judge (spec/sync-judgement.md §1 Unjudged blobs).
\* A logger L stands by entry e of S (a minting) while its judgement needs it,
\* and with it logs record blob R, which a receiver needs to judge e. Readers
\* r1 and r2 meet L and each other directly (every reader a source of every
\* other). L's need flips at most Flips times; between flips it logs or drops
\* e and R one at a time, in any order (an honest withdrawal: R may go first).
\* A receiver holding e without R pends it ("pend"); once it holds both it has
\* applied e ("app") and from then on judges e and R as L does (the converged
\* judgement the other models check), fetching or dropping them by `need`.
\*   Rule "keep":  a pending entry is kept.
\*   Rule "shown": dropped once no source shows e (the issue's direction).
\*   Rule "pass":  dropped once no source shows R (in the code: a complete pass
\*                 begun after it came ended still pending: every shown entry is
\*                 fetched within a pass).
\* Hide: a reader's stream shows e only once it applied it (FALSE: today, every
\* entry its store holds).
\* Memo: after an unjudged drop, a reader does not fetch e again while
\*   "none": never; "shown": some source shows e (a blob row kept while shown);
\*   "ground": no source shows R (until what decides it moves);
\*   "both": some source shows e and none shows R (a memo that ends once
\*           nothing could bring e back);
\*   "copy": some source shows e, keeping its pending copy ("copy"): what
\*           the copy awaits is fetched and applies it, as a pending one's.
\* Out: r1 may come to stand outdated at every source (a reader removed,
\* spec/sync-streams.md §4 Outdated members): its rows of what each source
\* shows then gain entries and lose none (`view`), and it fetches nothing
\* (served superseding entries alone); a complete pass ends still pending.
\*   "none": never; "once": and stays so; "back": and is whole again once,
\*   its rows then the sources' (a join from where it stood brings the
\*   deletions since).
\* Carry: what keeps a copy (Memo "copy"): "rows": its rows show e;
\*   "followed": a source it does not stand outdated at shows e.
EXTENDS Naturals

CONSTANTS Rule, Hide, Memo, Flips, Out, Carry

Readers == {"r1", "r2"}

VARIABLES need, flips, lshow, know, hE, hR, memo, out, outs, view
vars == <<need, flips, lshow, know, hE, hR, memo, out, outs, view>>

Show(r) ==
  (IF hE[r] /\ (know[r] = "app" \/ ~Hide) THEN {"e"} ELSE {})
  \cup (IF hR[r] THEN {"R"} ELSE {})

\* What the sources show r now.
Live(r, x) == x \in lshow \/ \E o \in Readers \ {r} : x \in Show(o)

\* What r's rows say the sources show.
Shown(r, x) == IF r = "r1" /\ out THEN x \in view ELSE Live(r, x)

\* Whether a copy of e is kept at r.
Carried(r) == Shown(r, "e") /\ (Carry = "rows" \/ ~(r = "r1" /\ out))

MemoHolds(r) ==
  CASE Memo = "shown"  -> Shown(r, "e")
    [] Memo = "ground" -> ~Shown(r, "R")
    [] Memo = "both"   -> Shown(r, "e") /\ ~Shown(r, "R")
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

Flip ==
  /\ flips < Flips
  /\ need' = ~need
  /\ flips' = flips + 1
  /\ UNCHANGED <<lshow, know, hE, hR, memo, out, outs, view>>

\* L logs or drops one of e, R as its need says.
LSet(x) ==
  /\ (need /\ x \notin lshow) \/ (~need /\ x \in lshow)
  /\ lshow' = IF need THEN lshow \cup {x} ELSE lshow \ {x}
  /\ UNCHANGED <<need, flips, know, hE, hR, memo, out, outs, view>>

\* r1 comes to stand outdated: its rows stand as they are.
Outdate ==
  /\ Out # "none"
  /\ outs = 0
  /\ out' = TRUE
  /\ outs' = 1
  /\ view' = {x \in {"e", "R"} : Live("r1", x)}
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, memo>>

\* An entry an outdated r1 is served comes into its rows; none leaves.
SeeAdd(x) ==
  /\ out
  /\ x \notin view
  /\ Live("r1", x)
  /\ view' = view \cup {x}
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, memo, out, outs>>

\* Whole again: its rows are the sources' once more.
Whole ==
  /\ Out = "back"
  /\ out
  /\ out' = FALSE
  /\ outs' = 2
  /\ view' = {}
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, memo>>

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
  /\ know' = [know EXCEPT ![r] = IF know[r] = "app" \/ hR[r] THEN "app" ELSE "pend"]
  /\ UNCHANGED <<need, flips, lshow, hR, memo, out, outs, view>>

\* R is wanted while e awaits it, or by the judgement once e applied.
FetchR(r) ==
  /\ Served(r)
  /\ ~hR[r]
  /\ Shown(r, "R")
  /\ know[r] \in {"pend", "copy"} \/ (know[r] = "app" /\ need)
  /\ hR' = [hR EXCEPT ![r] = TRUE]
  /\ know' = [know EXCEPT ![r] = "app"]
  /\ UNCHANGED <<need, flips, lshow, hE, memo, out, outs, view>>

\* An applied reader drops what its judgement no longer needs.
JudgedDrop(r) ==
  /\ know[r] = "app"
  /\ ~need
  /\ hE[r] \/ hR[r]
  /\ \/ hE' = [hE EXCEPT ![r] = FALSE] /\ UNCHANGED hR
     \/ hR' = [hR EXCEPT ![r] = FALSE] /\ UNCHANGED hE
  /\ UNCHANGED <<need, flips, lshow, know, memo, out, outs, view>>

\* The rule under test: a pending entry leaves; its pending commit counts as
\* never received.
UnjudgedDrop(r) ==
  /\ know[r] = "pend"
  /\ CASE Rule = "shown" -> ~Shown(r, "e")
       [] Rule = "pass"  -> ~Shown(r, "R") \/ ~Served(r)
       [] OTHER          -> FALSE
  /\ know' = [know EXCEPT ![r] = IF Memo = "copy" /\ Carried(r) THEN "copy" ELSE "none"]
  /\ hE' = [hE EXCEPT ![r] = FALSE]
  /\ memo' = [memo EXCEPT ![r] = Memo \notin {"none", "copy"}]
  /\ UNCHANGED <<need, flips, lshow, hR, out, outs, view>>

\* A kept copy goes once nothing carries it.
CopyGone(r) ==
  /\ know[r] = "copy"
  /\ ~Carried(r)
  /\ know' = [know EXCEPT ![r] = "none"]
  /\ UNCHANGED <<need, flips, lshow, hE, hR, memo, out, outs, view>>

Forget(r) ==
  /\ memo[r]
  /\ ~MemoHolds(r)
  /\ memo' = [memo EXCEPT ![r] = FALSE]
  /\ UNCHANGED <<need, flips, lshow, know, hE, hR, out, outs, view>>

Next ==
  \/ Flip
  \/ \E x \in {"e", "R"} : LSet(x) \/ SeeAdd(x)
  \/ Outdate \/ Whole
  \/ \E r \in Readers : FetchE(r) \/ FetchR(r) \/ JudgedDrop(r) \/ UnjudgedDrop(r) \/ Forget(r) \/ CopyGone(r)

Fairness ==
  /\ \A x \in {"e", "R"} : WF_vars(LSet(x))
  /\ WF_vars(Whole)
  /\ \A r \in Readers : WF_vars(FetchE(r)) /\ WF_vars(FetchR(r)) /\ WF_vars(JudgedDrop(r))
                        /\ WF_vars(UnjudgedDrop(r)) /\ WF_vars(Forget(r)) /\ WF_vars(CopyGone(r))

Spec == Init /\ [][Next]_vars /\ Fairness

\* Each reader served whole comes to hold e exactly while L needs it: nothing L
\* stands by is left unfetched (or dropped for good), nothing L withdrew is kept
\* for good.
Agree == <>[](\A r \in Readers : Served(r) => hE[r] = need)

\* No reader keeps e pending for good, nor a copy of it.
Settles == <>[](\A r \in Readers : know[r] \notin {"pend", "copy"})
====
