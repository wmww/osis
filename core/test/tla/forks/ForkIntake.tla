---- MODULE ForkIntake ----
\* spec/keys.md §9 Established (the path condition) and §2 Who rotates: which
\* held commits make an epoch count, judged by whose path, at nodes reading by
\* different sides and holding different commits.
\* Fork 1 on account X: P removes Q (rp), Q's side removes P (r2). Bob, holding
\* rp first, raises X to admin on doc Y: its box seals at X's keyset xo, which
\* carries rp. X held Y at L0 (0 none, 1 write) before the fork, taken in
\* everywhere. Fork 2 on X: K removes O (lo, carried by xo too), O removes K;
\* P, Bob and Carol never hold it. Views (a node's side): "p" (rp), "z" (r2),
\* "o" (rp, and O's side of fork 2: lo defeated, so xo not taken in), "u"
\* (no order, issues/no-order-takes-the-backdaters-side.md: every fork
\* lowering defeated, the walk z's). Every rotation after the raise names its
\* rotator's side (it boxes X at its side's keyset or records X left out,
\* notes/forks-principle.md), so an epoch is excluded wherever a name is
\* neither "s" (shared) nor the view.
\* One role of Y, Role (1 write, 2 admin). Authors: Bob, Carol, Olga (admins
\* by Y's own grants, valid and taken in everywhere), P (member of X on side p,
\* admin of Y by the raise: valid at p and o; taken in for keys at p, at o only
\* up to L0), Q (hostile, member of X on side z: valid at z and u, taken in up
\* to L0). Epoch 1 is Bob's, from before the fork.
\* Commits: "rot" (rotation commit of a new epoch), "rew" (a later rotation
\* commit re-writing an epoch's keyset and history box), "k0" (a `keys.0`
\* compaction snapshot: records with the dot each names), "s0" (a `secrets.0`
\* snapshot keying epochs). A snapshot covers the rotation commits of what it
\* carries (abs): a node holding a k0 and an s0, both valid in its view,
\* covering a commit never fetches it (spec/history.md §5), so lacks its header.
\* Writers (Bob p, Carol z, Olga o, P p) hold every commit; Readers fetch.
\* Rule (the path condition):
\*   "built" (spec/keys.md §9 before the rotation-commit rule: the header of the epoch's rotation
\*     commit, the earliest record's dot, where held; else waits unless some
\*     other held rotation commit of it or s0 keying it rests),
\*   "trust" (no header: no path read; before c34e63b347),
\*   "norew" (no header: snapshots alone read; before 7853b5aa26),
\*   "canon" (spec/keys.md §1, §9 as built: the epoch's own rotation commit
\*     alone, the earliest held commit whose own body writes its record, judged
\*     by its path; with none held, a k0 record's dot names a commit to fetch; snapshots and re-writes carry records and
\*     secrets, never authority; a snapshot covers a rotation commit only where
\*     an epoch established there supersedes its epoch),
\*   "canonhdr" (canon, the record's dot trusted).
\* Forge: a k0 record's dot may name any commit (a snapshot copy's dot is its
\*   writer's word: apply::keys::refresh_intro reads dots from the state,
\*   snapshot copies included; read, not probed).
\* Take (spec/keys.md §9 Taken in, spec/commits.md §4 Apply: which epochs a write
\* may name and be taken in): "est" (established alone), "list" (the rule as
\* built: established, or listed by the keyset of an epoch taken in, a k0 copy
\* of it included, and not waiting). A reader skips a rotation commit an
\* established epoch supersedes (Covered), so "est" leaves writes under it out.
EXTENDS Naturals, FiniteSets

CONSTANTS Rule, Forge, Take, L0, Role, Readers, Rotators, Snappers, Hostile, MaxH, MaxQ

Writers == {"Bob", "Carol", "Olga", "P"}
ViewOf(n) == CASE n \in {"Bob", "P", "Rp"} -> "p"
             [] n \in {"Carol", "Rz"} -> "z"
             [] n \in {"Olga", "Ro"} -> "o"
             [] n = "Du" -> "u"
Views == {"p", "z", "o", "u"}

\* ep: epochs [by, rc: true rotation commit, lists, nm: own name]
\* cm: commits [k, by, e (rot, rew), recs (k0: [e, dot]), keys (s0), abs]
\* h: what each reader holds; nh, nq: honest and hostile acts; made: no
\* more commits (readers fetch after: a commit never changes, and a fetch
\* depends only on what the reader holds, so every order is still reached)
VARIABLES ep, cm, h, nh, nq, made
vars == <<ep, cm, h, nh, nq, made>>
Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]
Min(S) == CHOOSE x \in S : \A y \in S : x <= y

Valid(v, a) == CASE a = "P" -> v \in {"p", "o"}
             [] a = "Q" -> v \in {"z", "u"}
             [] OTHER -> TRUE
\* the role a's path to Y gives at v for keys (§12 Taken in for keys)
Cap(v, a) == CASE a = "P" -> IF v = "p" THEN 2 ELSE L0
            [] a = "Q" -> L0
            [] OTHER -> 2
\* commit c's stated path rests at v for rotating Role (§2: judged up to Role)
Rests(v, c) == Valid(v, cm[c].by) /\ Cap(v, cm[c].by) >= Role

RECURSIVE Names(_)
Names(e) == {ep[e].nm} \cup UNION {Names(j) : j \in ep[e].lists}
NamesOK(v, e) == Names(e) \subseteq IF v = "u" THEN {"s"} ELSE {"s", v}

\* ---- the truth: every commit held, judged by the epoch's own rotation commit
RECURSIVE TWait(_, _)
TWait(v, e) == ~NamesOK(v, e) \/ ~Rests(v, ep[e].rc) \/ \E j \in ep[e].lists : TWait(v, j)
TCur(v) == LET E == {e \in DOMAIN ep : ~TWait(v, e)} IN {e \in E : ~\E f \in E : e \in ep[f].lists}

\* ---- a node holding H, judging at v by Rule
VH(H, v) == {c \in H : Valid(v, cm[c].by)}
Writes(c, e) == cm[c].k \in {"rot", "rew"} /\ cm[c].e = e
RecDots(H, v, e) == {c \in VH(H, v) : Writes(c, e)}
                    \cup {r.dot : r \in {r \in UNION {cm[c].recs : c \in {c \in VH(H, v) : cm[c].k = "k0"}} : r.e = e}}
Rec(H, v, e) == RecDots(H, v, e) # {}
\* canon: a k0 record's dot only points; the commit it names counts once held
\* and writing e by its own body
KDots(H, v, e) == {r.dot : r \in {r \in UNION {cm[c].recs : c \in {c \in VH(H, v) : cm[c].k = "k0"}} : r.e = e}}
Own(H, v, e) == {c \in VH(H, v) : Writes(c, e)}
Cands(H, v, e) == IF Rule = "canonhdr" THEN RecDots(H, v, e)
                  ELSE IF Own(H, v, e) # {} THEN Own(H, v, e) ELSE {d \in KDots(H, v, e) : d \notin H}
Canon == Rule \in {"canon", "canonhdr"}
Intro(H, v, e) == IF Canon THEN Min(Cands(H, v, e)) ELSE Min(RecDots(H, v, e))
S0s(H, v, e) == {c \in VH(H, v) : cm[c].k = "s0" /\ e \in cm[c].keys}
Carrier(H, v, e) == {c \in VH(H, v) : Writes(c, e)} # {} \/ S0s(H, v, e) # {}
Others(H, v, e) == ({c \in VH(H, v) : Writes(c, e)} \cup S0s(H, v, e)) \ {Intro(H, v, e)}
PathOK(H, v, e) ==
  LET i == Intro(H, v, e) IN
  CASE Canon -> Cands(H, v, e) = {} \/ i \notin H \/ Rests(v, i)
    [] i \in H -> Rests(v, i)
    [] Rule = "trust" -> TRUE
    [] Rule = "norew" -> S0s(H, v, e) = {} \/ \E c \in S0s(H, v, e) : Rests(v, c)
    [] OTHER -> Others(H, v, e) = {} \/ \E c \in Others(H, v, e) : Rests(v, c)
RECURSIVE Wait(_, _, _)
Wait(H, v, e) == Rec(H, v, e) /\ (~NamesOK(v, e) \/ ~PathOK(H, v, e) \/ \E j \in ep[e].lists : Wait(H, v, j))
Est(H, v, e) == Rec(H, v, e) /\ Carrier(H, v, e) /\ ~Wait(H, v, e)
                /\ (Canon => Cands(H, v, e) # {} /\ Intro(H, v, e) \in H)
Cur(H, v) == LET E == {e \in DOMAIN ep : Est(H, v, e)} IN {e \in E : ~\E f \in E : e \in ep[f].lists}
\* a write naming e is taken in: e established, or listed by an epoch taken in
\* whose keyset is held (its own commit or a k0 copy), e not waiting (lists name
\* lower epochs only, so the recursion ends)
RECURSIVE Taken(_, _, _)
Taken(H, v, e) == \/ Est(H, v, e)
                  \/ Take = "list" /\ ~Wait(H, v, e)
                     /\ \E f \in DOMAIN ep : e \in ep[f].lists /\ Rec(H, v, f) /\ Taken(H, v, f)

All == DOMAIN cm
HeldBy(n) == IF n \in Writers THEN All ELSE h[n]
\* a rotation commit a node never fetches: a k0 and an s0 valid in its view
\* cover it; canon: only once an epoch established here supersedes its epoch
Covered(H, v, c) == /\ \E a, b \in VH(H, v) : cm[a].k = "k0" /\ cm[b].k = "s0" /\ c \in cm[a].abs /\ c \in cm[b].abs
                    /\ Canon /\ cm[c].k \in {"rot", "rew"} =>
                         \E f \in DOMAIN ep : cm[c].e \in ep[f].lists /\ Est(H, v, f)

NewE(n, v) == [by |-> n, rc |-> Len(cm) + 1, lists |-> Cur(All, v), nm |-> v]
HRot(n) ==
  /\ n \in Rotators /\ nh < MaxH
  /\ ep' = Ext(ep, NewE(n, ViewOf(n)))
  /\ cm' = Ext(cm, [k |-> "rot", by |-> n, e |-> Len(ep) + 1, recs |-> {}, keys |-> {}, abs |-> {}])
  /\ ~made /\ nh' = nh + 1 /\ UNCHANGED <<h, nq, made>>
\* an honest snapshot: k0 every record it holds, with its true dot; s0 keying the
\* epochs established here (its own path rests in its view, `vouched_only`);
\* each covers the rotation commits of what it carries
HSnap(n) ==
  /\ n \in Snappers /\ nh < MaxH
  /\ LET v == ViewOf(n)
         est == {e \in DOMAIN ep : Est(All, v, e)}
         rec == {e \in DOMAIN ep : Rec(All, v, e)}
     IN \/ cm' = Ext(cm, [k |-> "k0", by |-> n, e |-> 0, keys |-> {},
                          recs |-> {[e |-> e, dot |-> ep[e].rc] : e \in rec},
                          abs |-> {c \in VH(All, v) : cm[c].k \in {"rot", "rew"} /\ cm[c].e \in rec}])
        \/ cm' = Ext(cm, [k |-> "s0", by |-> n, e |-> 0, recs |-> {},
                          keys |-> Cur(All, v),
                          abs |-> {c \in VH(All, v) : cm[c].k \in {"rot", "rew"} /\ cm[c].e \in est}])
  /\ ~made /\ nh' = nh + 1 /\ UNCHANGED <<ep, h, nq, made>>
\* Q rotates through the raise; re-writes its epoch; writes a k0 recording any
\* epoch (its dot any commit where Forge), an s0 keying its own; each covers
\* its own commits writing what it carries
QE == {e \in DOMAIN ep : ep[e].by = "Q"}
QAct ==
  /\ Hostile /\ nq < MaxQ
  /\ \/ /\ ep' = Ext(ep, NewE("Q", "z"))
        /\ cm' = Ext(cm, [k |-> "rot", by |-> "Q", e |-> Len(ep) + 1, recs |-> {}, keys |-> {}, abs |-> {}])
     \/ \E e \in QE : /\ cm' = Ext(cm, [k |-> "rew", by |-> "Q", e |-> e, recs |-> {}, keys |-> {}, abs |-> {}])
                      /\ UNCHANGED ep
     \/ \E e \in DOMAIN ep : \E d \in (IF Forge THEN 1..Len(cm) ELSE {ep[e].rc}) :
          /\ cm' = Ext(cm, [k |-> "k0", by |-> "Q", e |-> 0, keys |-> {}, recs |-> {[e |-> e, dot |-> d]},
                            abs |-> {c \in DOMAIN cm : cm[c].by = "Q" /\ Writes(c, e)}])
          /\ UNCHANGED ep
     \/ \E e \in QE : /\ cm' = Ext(cm, [k |-> "s0", by |-> "Q", e |-> 0, recs |-> {}, keys |-> {e},
                                        abs |-> {c \in DOMAIN cm : cm[c].by = "Q" /\ Writes(c, e)}])
                      /\ UNCHANGED ep
  /\ ~made /\ nq' = nq + 1 /\ UNCHANGED <<h, nh, made>>
Deliver(n) == made /\ \E c \in All \ h[n] :
  /\ ~Covered(h[n], ViewOf(n), c)
  /\ h' = [h EXCEPT ![n] = @ \cup {c}]
  /\ UNCHANGED <<ep, cm, nh, nq, made>>

Init == /\ ep = <<[by |-> "Bob", rc |-> 1, lists |-> {}, nm |-> "s"]>>
        /\ cm = <<[k |-> "rot", by |-> "Bob", e |-> 1, recs |-> {}, keys |-> {}, abs |-> {}]>>
        /\ h = [n \in Readers |-> {}] /\ nh = 0 /\ nq = 0 /\ made = FALSE
Next == \/ \E n \in Writers : HRot(n) \/ HSnap(n)
        \/ QAct
        \/ \E n \in Readers : Deliver(n)
        \/ ~made /\ made' = TRUE /\ UNCHANGED <<ep, cm, h, nh, nq>>
Spec == Init /\ [][Next]_vars

Nodes == Writers \cup Readers
\* Safe: a node establishes only what its side establishes judged by the
\* epoch's own rotation commit with every commit held
Safe == \A n \in Nodes : \A e \in DOMAIN ep : Est(HeldBy(n), ViewOf(n), e) => ~TWait(ViewOf(n), e)
\* NoGain (property 7): no node of a side that takes Q in establishes an epoch
\* Q made above what Q holds for keys there
NoGain == \A n \in Nodes : ViewOf(n) \in {"z", "u"} =>
            \A e \in QE : Role > L0 => ~Est(HeldBy(n), ViewOf(n), e)
\* Live: a reader holding everything it can fetch establishes every epoch its
\* side's writers write under (no reader stuck for good: nothing an honest
\* node must do is left, so a settled reader stays as it is)
Settled(n) == \A c \in All : c \in h[n] \/ Covered(h[n], ViewOf(n), c)
Live == \A n \in Readers : Settled(n) => TCur(ViewOf(n)) \subseteq Cur(h[n], ViewOf(n))
\* WLive: writers (every commit held) read what their side writes
WLive == \A n \in Writers : TCur(ViewOf(n)) = Cur(All, ViewOf(n))
\* NoStall: a writer establishes every epoch its side establishes judged by the
\* epoch's own rotation commit
NoStall == \A n \in Writers : \A e \in DOMAIN ep : ~TWait(ViewOf(n), e) => Est(All, ViewOf(n), e)
\* TakenSafe: no node takes in a write under an epoch its side, judging each
\* epoch by its own rotation commit with every commit held, makes wait
TakenSafe == \A n \in Nodes : \A e \in DOMAIN ep : Taken(HeldBy(n), ViewOf(n), e) => ~TWait(ViewOf(n), e)
\* TakenLive: a settled reader takes in a write under every epoch its side does
\* not make wait, its rotation commit covered or not
TakenLive == \A n \in Readers : Settled(n) => \A e \in DOMAIN ep : ~TWait(ViewOf(n), e) => Taken(h[n], ViewOf(n), e)
====
