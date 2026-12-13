---- MODULE ForkIntake ----
\* spec/keys.md §9 Established (the path condition), §9 Taken in for writes and
\* §2 Who rotates: which held commits make an epoch count, judged by whose path,
\* and which epochs a write may name and be taken in, at nodes reading by
\* different sides and holding different commits.
\* World "fork": fork 1 on account X: P removes Q (rp), Q's side removes P (r2).
\* Bob, holding rp first, raises X to admin on doc Y: its box seals at X's
\* keyset xo, which carries rp. X held Y at L0 (0 none, 1 write) before the
\* fork, taken in everywhere. Fork 2 on X: K removes O (lo, carried by xo too),
\* O removes K; P, Bob and Carol never hold it. Views (a node's side): "p"
\* (rp), "z" (r2), "o" (rp, and O's side of fork 2: lo defeated, so xo not
\* taken in), "u" (no order, spec/validity.md §5.2 Pending:
\* every fork lowering defeated, the walk z's). Every rotation after the raise
\* names its rotator's side (it boxes X at its side's keyset or records X left
\* out, notes/forks-principle.md), so an epoch is excluded wherever a name is
\* neither "s" (shared) nor the view.
\* One role of Y, Role (1 write, 2 admin). Authors: Bob, Carol, Olga (admins
\* by Y's own grants, valid and taken in everywhere), P (member of X on side p,
\* admin of Y by the raise: valid at p and o; taken in for keys at p, at o only
\* up to L0), Q (hostile, member of X on side z: valid at z and u, taken in up
\* to L0). Epoch 1 is Bob's, from before the fork.
\* World "derive" (spec/keys.md §3): Y is minted with admin M (no fork, one
\* view). Its read role is derived: one epoch per epoch of M, until Bob
\* (through M) freezes the current one in a grant to Carol (admin) and RF
\* (read, with history); then Bob and Carol rotate it. Ma rotates M; Mb, a
\* removed admin of M (Hostile), rotates M too, its commit invalid. Readers:
\* RM (through M: holds M's epochs and every secret) and RF (holds no epoch of
\* M; reads by its boxes and the history boxes they open).
\* Commits: "add" (a history add: an entry of an epoch's history box), "rot" (rotation commit of a new epoch, its history box naming the
\* epochs of `hist`, by their secrets or roles secrets (spec/keys.md §7), and
\* carrying the secrets of `carry`; a freezing grant is the frozen epoch's), "rew" (a later rotation
\* commit re-writing an epoch's keyset and history box), "k0" (a `keys.0`
\* compaction snapshot: the current records, each with the dot it names), "s0"
\* (a `secrets.0` snapshot keying the current epochs, copying the history box of
\* each epoch established at its writer). Each absorbs the rotation commits
\* before it (an s0 only those of epochs established at its writer). A node
\* holding a k0 and an s0, both valid in its view, absorbing a commit never
\* fetches it (Covered, spec/history.md §5), so lacks its header; and once a
\* legit epoch of the view supersedes it, its side's writers drop it (Gone,
\* spec/history.md §4 Kept for keys): nobody can fetch it.
\* Writers hold every commit, and make their history adds before the world
\* settles (`made`); Readers fetch.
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
\* Take (spec/keys.md §9 Taken in for writes): "rc" (the rule, one door: a
\*   valid rotation commit of the epoch held, and not waiting; a derived epoch
\*   where a valid rotation commit of its epoch of M is held, a reader of Y
\*   following M as a stub (its role commits); lists, history boxes and
\*   snapshots take nothing in; liveness by retention, spec/history.md §4 Kept
\*   for keys: a rotation commit is never covered nor dropped while a write
\*   names its epoch, here every epoch), "rc_drop" ("rc" with rotation commits
\*   covered and dropped once superseded, as before that retention), "ub"
\*   ("rc", and an epoch unbacked: no valid rotation commit of it held but an
\*   invalid one, every name of it held and none defeated: its keyset's and
\*   those of the keysets its boxes seal at, spec/keys.md §9 Taken in for
\*   writes), "ub_own" ("ub" reading its keyset's own names alone).
\* An epoch's name `nm` comes from its box to X at its side's keyset; its
\* keyset names the side itself (`kn`) only where it leaves X out.
\* Named (spec/wire.md §4 field 7: what a write under a derived epoch names):
\*   "skip" (its epoch of M; one the node does not know is not judged),
\*   "root" (the rule: its epoch of M; one not known waits), "own" (the epoch
\*   of its own thing).
\* Adder: fork, a hostile history add (spec/keys.md §4: it needs only the role
\*   its key names): H, a reader of Y valid on every side and holding every
\*   secret (as every node does here), puts an entry at any epoch carrying any
\*   earlier ones, the other side's included (MaxQ bounds it with Q's acts).
\* NoHist: an honest rotation or freeze may carry no secret in its history box
\*   (a grant without history, spec/keys.md §8); it still names the earlier
\*   epochs by their roles secrets.
EXTENDS Naturals, FiniteSets

CONSTANTS World, Rule, Forge, Take, Named, NoHist, L0, Role, Readers, Rotators, Snappers, Hostile, Adder, MaxH, MaxQ, MaxM

Fork == World = "fork"
Writers == IF Fork THEN {"Bob", "Carol", "Olga", "P"} ELSE {"Bob", "Carol"}
ViewOf(n) == IF ~Fork THEN "p"
             ELSE CASE n \in {"Bob", "P", "Rp"} -> "p"
                    [] n \in {"Carol", "Rz"} -> "z"
                    [] n \in {"Olga", "Ro"} -> "o"
                    [] n = "Du" -> "u"
\* holds the epochs of M (and so every secret of Y: M is boxed in each)
KnowsM(n) == ~Fork /\ n \in {"Bob", "RM"}

\* ep: epochs [th: "Y" or "M", kind: "rand", "der" (derived) or "froz",
\* by, rc: true rotation commit (0: none), lists, hist and carry: the epochs
\* its rotation commit's history box names and those whose secrets it
\* carries, nm: own name, kn: its keyset's own name, root: a derived or
\* frozen epoch's epoch of M]
\* cm: commits [k, by, e (rot, rew), recs (k0: [e, dot]), keys (s0), hists
\* (s0: the epochs whose history box it copies), abs]
\* h: what each reader holds; nh, nq, nmr: honest, hostile and M acts; made:
\* no more commits (readers fetch after: a commit never changes, and a fetch
\* depends only on what the reader holds, so every order is still reached)
VARIABLES ep, cm, h, nh, nq, nmr, made
vars == <<ep, cm, h, nh, nq, nmr, made>>
Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]
Min(S) == CHOOSE x \in S : \A y \in S : x <= y
YE == {e \in DOMAIN ep : ep[e].th = "Y"}

Valid(v, a) == CASE a = "P" -> v \in {"p", "o"}
             [] a = "Q" -> v \in {"z", "u"}
             [] a = "Mb" -> FALSE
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

\* ---- the truth: every commit held, judged by the epoch's own rotation commit;
\* a derived epoch by its epoch of M
RECURSIVE TWait(_, _)
TWait(v, e) == IF ep[e].kind = "der" THEN TWait(v, ep[e].root)
               ELSE ~NamesOK(v, e) \/ ~Rests(v, ep[e].rc) \/ \E j \in ep[e].lists : TWait(v, j)
TCur(v) == LET E == {e \in YE : ~TWait(v, e)} IN {e \in E : ~\E f \in E : e \in ep[f].lists}
CurM == LET E == {m \in DOMAIN ep : ep[m].th = "M" /\ ~TWait("p", m)} IN {m \in E : ~\E f \in E : m \in ep[f].lists}
Boxed == \E e \in YE : ep[e].kind = "froz"

\* ---- a node holding H, judging at v by Rule (random and frozen epochs of Y)
VH(H, v) == {c \in H : Valid(v, cm[c].by)}
Writes(c, e) == cm[c].k \in {"rot", "rew"} /\ cm[c].e = e
KDots(H, v, e) == {r.dot : r \in {r \in UNION {cm[c].recs : c \in {c \in VH(H, v) : cm[c].k = "k0"}} : r.e = e}}
Own(H, v, e) == {c \in VH(H, v) : Writes(c, e)}
RecDots(H, v, e) == Own(H, v, e) \cup KDots(H, v, e)
Rec(H, v, e) == RecDots(H, v, e) # {}
\* canon: a k0 record's dot only points; the commit it names counts once held
\* and writing e by its own body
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
EstR(H, v, e) == Rec(H, v, e) /\ Carrier(H, v, e) /\ ~Wait(H, v, e)
                 /\ (Canon => Cands(H, v, e) # {} /\ Intro(H, v, e) \in H)

All == DOMAIN cm
HeldBy(n) == IF n \in Writers THEN All ELSE h[n]
\* ---- node n
\* established: a derived epoch where its epoch of M is (M's own rule is not
\* modelled: an epoch of M is established where known and Mb's is nowhere)
Est(n, e) == IF ep[e].kind = "der" THEN KnowsM(n) /\ ~TWait(ViewOf(n), ep[e].root)
             ELSE EstR(HeldBy(n), ViewOf(n), e)
Cur(n) == LET E == {e \in YE : ep[e].kind # "der" /\ Est(n, e)} IN
          IF Fork \/ Boxed THEN {e \in E : ~\E f \in E : e \in ep[f].lists}
          ELSE {e \in YE : ep[e].kind = "der" /\ ep[e].root \in CurM}
\* the entries of f's history box held: its own commit's, history adds, s0
\* copies; what they name, and the secrets they carry
HistRecs(n, f) == LET V == VH(HeldBy(n), ViewOf(n)) IN
                    {[names |-> ep[f].hist, carry |-> ep[f].carry] : c \in {c \in V : Writes(c, f)}}
                    \cup {[names |-> cm[c].keys, carry |-> cm[c].keys] : c \in {c \in V : cm[c].k = "add" /\ cm[c].e = f}}
                    \cup {r.box : r \in {r \in UNION {cm[c].hists : c \in {c \in V : cm[c].k = "s0"}} : r.e = f}}
AllNamed(n, f) == UNION {r.names : r \in HistRecs(n, f)}
Carried(n, f) == UNION {r.carry : r \in HistRecs(n, f)}
BoxHeld(n, e) == \E c \in VH(HeldBy(n), ViewOf(n)) : (cm[c].k = "rot" /\ cm[c].e = e) \/ (cm[c].k = "s0" /\ e \in cm[c].keys)
\* n holds e's secret: through M, by a box (Carol and RF hold one at every
\* epoch from the freeze on), or by a history box an epoch it holds opens
RECURSIVE Sec(_, _)
Sec(n, e) == \/ Fork \/ KnowsM(n)
             \/ (ep[e].kind # "der" /\ BoxHeld(n, e))
             \/ \E g \in YE : g > e /\ e \in Carried(n, g) /\ Sec(n, g)
\* taken in for writes: by a valid rotation commit held alone. An epoch of M
\* is known where M's epochs are held, or its rotation commit is (a reader of
\* Y follows M as a stub, its role commits among it). A derived epoch of Y names no
\* epoch of M a node can tell without M's secret (its nonce comes from its
\* secret, spec/crypto.md §3), so where a write names it (`Named` "own") it is
\* taken in only through M; a write naming its epoch of M is taken in where
\* that one is.
MKnown(n, m) == KnowsM(n) \/ ep[m].rc \in HeldBy(n)
MTaken(n, m) == MKnown(n, m) /\ ~TWait(ViewOf(n), m)
Invalid(H, v, e) == {c \in H : ~Valid(v, cm[c].by) /\ Writes(c, e)}
OkAt(v) == IF v = "u" THEN {"s"} ELSE {"s", v}
Unbacked(n, e) == LET H == HeldBy(n) v == ViewOf(n) IN
                  /\ Take \in {"ub", "ub_own"} /\ Own(H, v, e) = {} /\ Invalid(H, v, e) # {}
                  /\ IF Take = "ub" THEN ep[e].nm \in OkAt(v) ELSE ep[e].kn \in OkAt(v)
Taken(n, e) == IF ep[e].kind = "der" THEN KnowsM(n) /\ ~TWait(ViewOf(n), ep[e].root)
                 ELSE (Own(HeldBy(n), ViewOf(n), e) # {} /\ ~Wait(HeldBy(n), ViewOf(n), e)) \/ Unbacked(n, e)

\* ---- a write: the epoch of Y it is sealed under, named as itself, or (r) by
\* its epoch of M (a derived one, or a frozen one written before the freeze);
\* X: a made-up epoch (of M, where named so), known nowhere
X == [e |-> 0, r |-> FALSE]
Forms == {[e |-> e, r |-> FALSE] : e \in {e \in YE : Named = "own" \/ ep[e].kind # "der"}}
         \cup (IF Named = "own" THEN {} ELSE {[e |-> e, r |-> TRUE] : e \in {e \in YE : ep[e].root # 0}})
         \cup (IF Fork THEN {} ELSE {X})
TakenW(n, w) == IF w = X THEN Named = "skip"
                ELSE IF w.r THEN IF MKnown(n, ep[w.e].root) THEN MTaken(n, ep[w.e].root) ELSE Named = "skip"
                ELSE Taken(n, w.e)
LegitW(v, w) == w # X /\ ~TWait(v, IF w.r THEN ep[w.e].root ELSE w.e)

\* a rotation commit a node never fetches: a k0 and an s0 valid in its view
\* absorb it; canon: only once an epoch established here supersedes its epoch
Absorbed(H, v, c) == \E a, b \in VH(H, v) : cm[a].k = "k0" /\ cm[b].k = "s0" /\ c \in cm[a].abs /\ c \in cm[b].abs
\* an epoch's rotation commit is kept while a write names it (every epoch)
Kept(c) == Take \in {"rc", "ub", "ub_own"} /\ cm[c].k = "rot"
Covered(n, c) == /\ ~Kept(c)
                 /\ Absorbed(h[n], ViewOf(n), c)
                 /\ Canon /\ cm[c].k \in {"rot", "rew"} => \E f \in YE : cm[c].e \in ep[f].lists /\ Est(n, f)
\* dropped by every writer of side v: absorbed, and superseded by a legit epoch
Gone(v, c) == /\ ~Kept(c) /\ cm[c].k \in {"rot", "rew"} /\ Absorbed(All, v, c)
              /\ \E f \in YE : cm[c].e \in ep[f].lists /\ ~TWait(v, f)
\* every commit, M's too (a derived epoch is taken in by its epoch of M's)
YC == DOMAIN cm

\* an honest history box: every established epoch of Y its writer holds, by its
\* secret (or, without history, its roles secret)
HistOf(n) == {e \in YE : Est(n, e) /\ Sec(n, e)}
Carries(n) == {HistOf(n)} \cup (IF NoHist THEN {{}} ELSE {})
NewE(n, hs, cs) == [th |-> "Y", kind |-> "rand", by |-> n, rc |-> Len(cm) + 1, lists |-> Cur(n), hist |-> hs, carry |-> cs,
                    nm |-> IF Fork THEN ViewOf(n) ELSE "s", kn |-> "s", root |-> 0]
Commit(k, n, e) == [k |-> k, by |-> n, e |-> e, recs |-> {}, keys |-> {}, hists |-> {}, abs |-> {}]
HRot(n) ==
  /\ n \in Rotators /\ nh < MaxH /\ (Fork \/ Boxed)
  /\ \E cs \in Carries(n) : ep' = Ext(ep, NewE(n, HistOf(n), cs))
  /\ cm' = Ext(cm, Commit("rot", n, Len(ep) + 1))
  /\ ~made /\ nh' = nh + 1 /\ UNCHANGED <<h, nq, nmr, made>>
\* derive: Bob's grant to Carol and RF freezes Y's current derived epoch
Freeze ==
  /\ ~Fork /\ ~Boxed /\ nh < MaxH
  /\ \E d \in Cur("Bob") : \E cs \in Carries("Bob") :
       /\ ep' = [ep EXCEPT ![d].kind = "froz", ![d].rc = Len(cm) + 1, ![d].by = "Bob", ![d].hist = HistOf("Bob") \ {d}, ![d].carry = cs \ {d}]
       /\ cm' = Ext(cm, Commit("rot", "Bob", d))
  /\ ~made /\ nh' = nh + 1 /\ UNCHANGED <<h, nq, nmr, made>>
\* derive: a rotation of M, by Ma (honest) or Mb (its commit invalid), and
\* the epoch of Y derived from it
MEpoch(a) ==
  /\ ep' = Ext(Ext(ep, [th |-> "M", kind |-> "rand", by |-> a, rc |-> Len(cm) + 1, lists |-> CurM, hist |-> {}, carry |-> {}, nm |-> "s", kn |-> "s", root |-> 0]),
               [th |-> "Y", kind |-> "der", by |-> a, rc |-> 0, lists |-> {}, hist |-> {}, carry |-> {}, nm |-> "s", kn |-> "s", root |-> Len(ep) + 1])
  /\ cm' = Ext(cm, Commit("rot", a, Len(ep) + 1))
MRot == ~Fork /\ nmr < MaxM /\ MEpoch("Ma") /\ ~made /\ nmr' = nmr + 1 /\ UNCHANGED <<h, nh, nq, made>>
MBad == ~Fork /\ Hostile /\ nq < MaxQ /\ MEpoch("Mb") /\ ~made /\ nq' = nq + 1 /\ UNCHANGED <<h, nh, nmr, made>>
\* an honest snapshot: k0 the current records, with their true dots; s0 keying
\* the current epochs and copying each established epoch's history box
\* (`vouched_only`)
HSnap(n) ==
  /\ n \in Snappers /\ nh < MaxH /\ (Fork \/ Boxed)
  /\ LET v == ViewOf(n)
         rot == {c \in VH(All, v) : cm[c].k \in {"rot", "rew"} /\ ep[cm[c].e].th = "Y"}
     IN \/ cm' = Ext(cm, [Commit("k0", n, 0) EXCEPT !.recs = {[e |-> e, dot |-> ep[e].rc] : e \in Cur(n)}, !.abs = rot])
        \/ cm' = Ext(cm, [Commit("s0", n, 0) EXCEPT !.keys = Cur(n),
                          !.hists = {[e |-> e, box |-> [names |-> AllNamed(n, e), carry |-> Carried(n, e)]] :
                                     e \in {e \in YE : ep[e].kind # "der" /\ Est(n, e)}},
                          !.abs = {c \in rot : Est(n, cm[c].e)}])
  /\ ~made /\ nh' = nh + 1 /\ UNCHANGED <<ep, h, nq, nmr, made>>
\* a history add (spec/keys.md §13): a writer holding an established epoch whose
\* history box lacks an earlier established epoch it holds adds an entry;
\* bounded by what it holds, so outside MaxH, and done before the world settles;
\* fork only (derive: RF's links hold without one, FD_rule)
Missing(n, e) == {x \in HistOf(n) : x < e} \ AllNamed(n, e)
AddsDone == ~Fork \/ \A n \in Writers : \A e \in YE : ep[e].kind # "der" /\ Est(n, e) => Missing(n, e) = {}
HAdd(n) ==
  /\ Fork
  /\ \E e \in YE : /\ ep[e].kind # "der" /\ Est(n, e) /\ Missing(n, e) # {}
                 /\ cm' = Ext(cm, [Commit("add", n, e) EXCEPT !.keys = Missing(n, e)])
  /\ ~made /\ UNCHANGED <<ep, h, nh, nq, nmr, made>>
\* fork: Q rotates through the raise, its history box carrying any epoch whose
\* or roles secret it may hold (shared or z's); re-writes its epoch; writes a k0
\* recording any epoch (its dot any commit where Forge), an s0 keying its own;
\* each absorbs its own commits writing what it carries
QE == {e \in YE : ep[e].by = "Q"}
QHolds == {e \in YE : ep[e].nm \in {"s", "z"}}
QAct ==
  /\ Fork /\ Hostile /\ nq < MaxQ
  /\ \/ \E hs \in SUBSET QHolds :
          /\ \E kn \in {"s", "z"} : ep' = Ext(ep, [NewE("Carol", hs, hs) EXCEPT !.by = "Q", !.kn = kn])
          /\ cm' = Ext(cm, Commit("rot", "Q", Len(ep) + 1))
     \/ \E e \in QE : /\ cm' = Ext(cm, Commit("rew", "Q", e))
                      /\ UNCHANGED ep
     \/ \E e \in YE : \E d \in (IF Forge THEN 1..Len(cm) ELSE {ep[e].rc}) :
          /\ cm' = Ext(cm, [Commit("k0", "Q", 0) EXCEPT !.recs = {[e |-> e, dot |-> d]},
                            !.abs = {c \in DOMAIN cm : cm[c].by = "Q" /\ Writes(c, e)}])
          /\ UNCHANGED ep
     \/ \E e \in QE : /\ cm' = Ext(cm, [Commit("s0", "Q", 0) EXCEPT !.keys = {e},
                                        !.abs = {c \in DOMAIN cm : cm[c].by = "Q" /\ Writes(c, e)}])
                      /\ UNCHANGED ep
  /\ ~made /\ nq' = nq + 1 /\ UNCHANGED <<h, nh, nmr, made>>
HAddH ==
  /\ Fork /\ Adder /\ nq < MaxQ
  /\ \E e \in YE : \E s \in (SUBSET {x \in YE : x < e}) \ {{}} :
       cm' = Ext(cm, [Commit("add", "H", e) EXCEPT !.keys = s])
  /\ ~made /\ nq' = nq + 1 /\ UNCHANGED <<ep, h, nh, nmr, made>>
Deliver(n) == made /\ \E c \in YC \ h[n] :
  /\ ~Covered(n, c) /\ ~Gone(ViewOf(n), c)
  /\ h' = [h EXCEPT ![n] = @ \cup {c}]
  /\ UNCHANGED <<ep, cm, nh, nq, nmr, made>>

Init == /\ ep = IF Fork THEN <<[th |-> "Y", kind |-> "rand", by |-> "Bob", rc |-> 1, lists |-> {}, hist |-> {}, carry |-> {}, nm |-> "s", kn |-> "s", root |-> 0]>>
                ELSE <<[th |-> "M", kind |-> "rand", by |-> "Ma", rc |-> 1, lists |-> {}, hist |-> {}, carry |-> {}, nm |-> "s", kn |-> "s", root |-> 0],
                       [th |-> "Y", kind |-> "der", by |-> "Ma", rc |-> 0, lists |-> {}, hist |-> {}, carry |-> {}, nm |-> "s", kn |-> "s", root |-> 1]>>
        /\ cm = <<Commit("rot", IF Fork THEN "Bob" ELSE "Ma", 1)>>
        /\ h = [n \in Readers |-> {}] /\ nh = 0 /\ nq = 0 /\ nmr = 0 /\ made = FALSE
Next == \/ \E n \in Writers : HRot(n) \/ HSnap(n) \/ HAdd(n)
        \/ Freeze \/ MRot \/ MBad \/ QAct \/ HAddH
        \/ \E n \in Readers : Deliver(n)
        \/ ~made /\ AddsDone /\ made' = TRUE /\ UNCHANGED <<ep, cm, h, nh, nq, nmr>>
Spec == Init /\ [][Next]_vars

Nodes == Writers \cup Readers
\* Safe: a node establishes only what its side establishes judged by the
\* epoch's own rotation commit with every commit held
Safe == \A n \in Nodes : \A e \in YE : Est(n, e) => ~TWait(ViewOf(n), e)
\* NoGain (property 7): no node of a side that takes Q in establishes an epoch
\* Q made above what Q holds for keys there
NoGain == \A n \in Nodes : ViewOf(n) \in {"z", "u"} =>
            \A e \in QE : Role > L0 => ~Est(n, e)
\* Live: a reader holding everything it can fetch establishes every epoch its
\* side's writers write under (no reader stuck for good: nothing an honest
\* node must do is left, so a settled reader stays as it is)
Settled(n) == \A c \in YC : c \in h[n] \/ Covered(n, c) \/ Gone(ViewOf(n), c)
Live == \A n \in Readers : Settled(n) => TCur(ViewOf(n)) \subseteq Cur(n)
\* WLive: writers (every commit held) read what their side writes
WLive == \A n \in Writers : TCur(ViewOf(n)) = Cur(n)
\* NoStall: a writer establishes every epoch its side establishes judged by the
\* epoch's own rotation commit
NoStall == \A n \in Writers : \A e \in YE : ~TWait(ViewOf(n), e) => Est(n, e)
\* TakenSafe: no node takes in a write under an epoch its side, judging each
\* epoch by its own rotation commit (a derived one by its epoch of M) with
\* every commit held, makes wait, nor under one made up
TakenSafe == \A n \in Nodes : \A w \in Forms : TakenW(n, w) => LegitW(ViewOf(n), w)
\* TakenSide (the unbacked rules): no node takes in a write under an epoch of
\* Y naming a lowering its side defeats, nor under one made up
TakenSide == \A n \in Nodes : \A w \in Forms : TakenW(n, w) => w # X /\ (w.r \/ NamesOK(ViewOf(n), w.e))
\* probes (each must fail): a settled reader takes in a write under a
\* derived epoch from before the freeze, or from after it
Frozen == CHOOSE e \in YE : ep[e].kind = "froz"
NeverBefore == \A n \in Readers : Settled(n) /\ Boxed =>
                 ~\E e \in YE : e < Frozen /\ ep[e].kind = "der" /\ ~KnowsM(n) /\ TakenW(n, [e |-> e, r |-> Named # "own"])
NeverAfter == \A n \in Readers : Settled(n) /\ Boxed =>
                 ~\E e \in YE : e > Frozen /\ ep[e].kind = "der" /\ ~KnowsM(n) /\ TakenW(n, [e |-> e, r |-> Named # "own"])
\* TakenLive: a settled reader takes in every write it can open under an epoch
\* its side does not make wait, however far back
TakenLive == \A n \in Readers : Settled(n) => \A w \in Forms : LegitW(ViewOf(n), w) /\ Sec(n, w.e) => TakenW(n, w)
====
