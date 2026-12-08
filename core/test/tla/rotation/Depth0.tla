-------------------------------- MODULE Depth0 --------------------------------
(* Depth-0 sealing (notes/keys-holders.md): a     *)
(* rotation, re-seal or write of thing a never looks inside a holder h  *)
(* past what the node itself holds: an epoch of h whose secret it holds and  *)
(* that misses a departure from h it knows, not its own, is blocked          *)
(* (Blocked), as is one whose secret it lacks made before such a departure   *)
(* (Order), and so is                                                        *)
(* one boxing a thing at a blocked epoch (sealing there was encrypting      *)
(* under it); h is left out of a rotation at a blocked keyset.              *)
(* It seals h at h's newest valid keyset it holds that is or lists every     *)
(* keyset the boxes to h at a's current epochs name (anchors); a box of the   *)
(* epoch it would encrypt under is stale when the keyset it names is invalid *)
(* or listed as superseded by a held valid keyset, and then it rotates first; *)
(* a fork alone makes no rotation due; a rotation finding no keyset of h    *)
(* descending from every anchor is not made here (the build seals h jointly *)
(* at both forks: Joint.tla), and any removal may go without its rotation   *)
(* (a superset of the built cases: a self-removal, Authority failing).      *)
(* Rotating needs only the role to rotate (notes/keys.md): a rotation         *)
(* supersedes every current epoch, those whose secret the rotator lacks too  *)
(* (made before a departure it knows, such an epoch makes it rotate: Order), *)
(* and any holder of an                                                       *)
(* earlier secret that no history entry of a current epoch it holds lists    *)
(* adds one (HistAdd), unless that epoch is blocked at it.                   *)
(* Every rule judges the boxes a node holds valid. Role cycles (rule 4,      *)
(* notes/keys-holders.md):                                                   *)
(* no key cycles: grants for keys in an agreed order, one closing a cycle over  *)
(* the earlier ones gives no key access, judged over the grants a node     *)
(* holds; a keyset boxing a holder without key access is stale (taint).     *)
(* A writer through holders rotates only sealing a holder at a   *)
(* keyset whose secret it holds (possession); a writer that wrote a        *)
(* thing with derived epochs under a derived secret no current epoch's     *)
(* history carries merges                                                    *)
(* it.                                                                       *)
(* Several things, read role only; a thing's keyset is its read epoch (boxes *)
(* to h at keyset k open with epoch k's secret). Crypto is access: a node's   *)
(* secrets are the closure, from its node key, over the boxes and history   *)
(* boxes of the commits it holds; a removed node's reach is the same        *)
(* closure over every box ever written. Coverage of a's own departures is     *)
(* frozen (an epoch covers the departures its rotator knew); establishment,   *)
(* stores, steps and claims are Rotation.tla's and left out here.              *)
EXTENDS Naturals, FiniteSets, Sequences

CONSTANTS ActSeq,     \* thing names; initial epoch i is ActSeq[i]'s
          Mem,        \* {<<thing, holder>>}: direct holders (nodes, things)
          Adm,        \* {<<thing, node>>}: admins (rotate, re-seal, write);
                      \* each is a direct node holder of its thing
          Learners,   \* honest nodes: learn commits, act
          Deps,       \* {<<node, thing, remover>>}: removals, once each
          Eager,      \* {<<node, thing>>}: one unprompted rotation each
                      \* (an ignorant fork when made before the removal)
          Forgers,    \* removed nodes (admins of what they left) that write
                      \* a keyset of it once, listing every keyset made
          WriteTo,    \* things content is written to
          Writes,     \* bound on content writes
          MaxE,       \* bound on epochs, initial ones included
          Grants,     \* rule 4: the grants for keys of Mem in the agreed order
          Hidden,     \* rule 4: {<<node, grant>>}: grants a node does not
                      \* hold at first (it learns them later); a node's
                      \* grant listed in Grants is held the same way (a
                      \* concurrent grant: a rotation by a node lacking it
                      \* leaves the node out)
          MaxBlind,   \* rule 4: bound on blind boxes (to a holder with no
                      \* key access, sealed by a node missing a grant): the
                      \* ignorance window, as one-shot adversary steps
          Via,        \* {<<node, thing>>}: writers of the thing through
                      \* holders (rotate, re-seal, write while they do
                      \* not know a removal of theirs from a thing holding it)
          NoSync,     \* {<<node, thing>>}: units a node does not sync; it
                      \* learns a thing's commits under its own unit or a
                      \* target's (keys.0 of a holder), logged removals under its units
          Split,      \* TRUE: a holder's keys.0 under a target's unit
                      \* arrives without the keysets it names (they are
                      \* carried under the holder's own unit only)
          MaxRace,    \* bound on derived-write merges made by a node lacking an
                      \* epoch of the thing (two racing fork again): the
                      \* concurrency window, as adversary steps
          Walk,       \* Blocked's box clause (issues/blocked-walk-stops-at-
                      \* readers.md): "rotator" (an epoch boxing a thing at a
                      \* blocked keyset is blocked only where the node may
                      \* rotate it), "out" (wherever the node holds it; Seal
                      \* leaves the thing out), "wait" (as "out", but a node
                      \* that may not rotate the thing at the blocked keyset
                      \* makes no rotation leaving it out: it waits), "mark"
                      \* (as "out", and the rotation records the keyset it left
                      \* the thing out at; Seal then takes only a keyset listing
                      \* it, by any node)
          MintAdm,   \* {<<thing, mint admin>>}: mint-admin record grants (in Mem
                      \* and Grants, ordered before every other grant)
          Derived,      \* {<<thing, mint admin>>}: the thing first derived its
                      \* secrets from its mint admin; its initial epoch is
                      \* its own-secrets rotation, history boxing the derived
                      \* secret of the mint admin's initial epoch
          Unaware,    \* {<<node, thing>>}: the node lacks the thing's initial
                      \* epoch at first (learns it fairly); a thing deriving
                      \* it holds no own epoch of it writes under
                      \* the derived secret of the mint admin's newest epoch
          Destroyable \* things that may be destroyed, once each (spec/history.md \S 11
                      \* Destruction): nobody writes one after (no rotation, box,
                      \* removal, add or content), its epochs and re-seals are
                      \* learned by nobody new (its bodies are dropped), and
                      \* its removals travel as logged copies (frozen history)

Acts == {ActSeq[i] : i \in 1..Len(ActSeq)}
DerivedActs == {q[1] : q \in Derived}
MintAdmOf(t) == CHOOSE f \in Acts : <<t, f>> \in Derived
\* a grant removal: <<holder, target, remover>> in Deps
ActDep(dp) == dp[1] \in Acts
Holders(a) == {m[2] : m \in {q \in Mem : q[1] = a}}
ActHolders(a) == Holders(a) \cap Acts
AllHolders == {m[2] : m \in Mem}

Named(bs) == {b.key.k : b \in {c \in bs : c.key.t = "k"}}

RECURSIVE Fix(_, _)
Fix(F(_), S) == LET T == F(S) IN IF T = S THEN S ELSE Fix(F, T)

\* things holding h, transitively (h itself only on a cycle)
HClos(h) == Fix(LAMBDA S : S \cup UNION {ActHolders(b) : b \in S}, ActHolders(h))

\* rule 4: over grant set E (<<a, h>>: h holds a role on a), the things whose
\* secrets h's key yields; greedy in the agreed order over the grants G held:
\* a grant whose holder's key a's key already yields gives no key access
GAll == {Grants[i] : i \in 1..Len(Grants)}
ASSUME \A i, j \in 1..Len(Grants) : (Grants[j] \in MintAdm /\ Grants[i] \notin MintAdm) => j < i
ASSUME MintAdm \subseteq GAll /\ Derived \subseteq MintAdm
\* grants some node lacks at first are made later: initial epochs do not box
\* them, a hidden grant's box is a knowing admin's re-seal (an instance
\* overrides GLate with {} for grants made before the initial epoch, which
\* a node lacks only at first)
GLate == {q[2] : q \in Hidden}
Yields(E, h) == Fix(LAMBDA S : S \cup {q[1] : q \in {r \in E : r[2] \in S}}, {h})
RECURSIVE KeyedTo(_, _)
KeyedTo(G, i) == IF i = 0 THEN {} ELSE
  LET E == KeyedTo(G, i - 1)
      g == Grants[i]
  IN IF g \in G /\ g[2] \notin Yields(E, g[1]) THEN E \cup {g} ELSE E
\* (a constant table: TLC evaluates it once)
KeyMap == [G \in SUBSET GAll |-> LET E == KeyedTo(G, Len(Grants)) IN
             [a \in Acts |-> {h \in Holders(a) : (h \notin Acts /\ <<a, h>> \notin GAll) \/ <<a, h>> \in E}]]
KeyIn(G, a) == KeyMap[G][a]
GNow(dn) == GAll \ {<<dp[2], dp[1]>> : dp \in {q \in dn : ActDep(q)}}

\* spec/keys.md §12 Carried: a rotation may be learned before
\* the keysets its boxes name (carried as separate blobs), and the next
\* sealing of that thing takes the older keyset held, which a party removed
\* from it may open; FALSE: they come along
Late == FALSE
\* pf: the keysets a rotation seals each holder at, read only by the
\* rejected AsOf rule below (Stale reads boxes alone, spec/keys.md \S 5 Holders' keysets)
\* a writer through holders whose proofs are not judged (under the
\* rejected Possession rule, a keyset the node holds no valid body of before
\* the commit shows its holder there): Bogus {<<node, thing, how>>} (Eager
\* pairs), its unprompted rotation instead seals and proves each holder
\* it boxes at a keyset no node holds (how "made": a fresh epoch of the holder
\* made by the node, learned by nobody), or (how "back") at the holder's
\* newest valid keyset it knows, whose secret it need not hold, its rotation
\* stamped before every rotation (backdated). Either needs no possession.
Bogus == {}
\* candidate rule (rejected: partial, and a cascade left a holder out): a
\* proof a rotation of a carries naming a keyset of h that x held no valid body
\* of before the rotation (none at all, or only ordered after it: Possession did
\* not judge it) is a stale box of its epoch where x holds a valid keyset of h;
\* FALSE: not judged, the leak of a Bogus rotation without Travel
AsOf == FALSE
\* lowerings travel with keys (spec/keys.md \S 5, Carried lowerings; built):
\* a keyset carries the removals of writers through holders (Via
\* nodes) and of admins from its thing or a thing below it that its
\* rotator held (kw), and a node holds a keyset only with what it carries;
\* FALSE (negative control): a keyset carries only its own thing's names,
\* judged by nobody above
Travel == TRUE
\* the rejected possession rule (negative control): a writer through holder
\* things rotates only sealing one at a keyset whose secret it holds; FALSE
\* (built): no possession rule
Possession == FALSE
\* Rogue {<<node, holder h, thing a>>}: the node, a writer of h and
\* of a through holders, acting whatever it knows (it ignores its
\* removal), once: it rotates h listing every honest keyset of h made so far
\* (a keyset descending from h's knowing one), sealing h's holders at
\* the newest keyset it holds the secret of, then rotates a sealing h at that
\* keyset (notes/keys-holders.md, Carried lowerings, the first leak)
Rogue == {}
\* a node that holds a thing's keysets (certificates under a target's sync
\* ID) and none of its boxes: BoxBlind {<<node, thing>>}; it judges that
\* thing's epochs by order (spec/keys.md \S 5 Stale reads boxes alone; a
\* grant or re-seal records nothing)
BoxBlind == {}
\* spec/keys.md §11 Encrypting under: a box carrying an epoch's secret is
\* encrypted under its recipient's key, not under that epoch, so a re-seal
\* boxes a current holder at every current epoch whose secret the node holds,
\* a blocked one included (at a keyset Seal allows: nobody new reads under the
\* epoch); FALSE: carrying counts as encrypting under the carried epoch
CarryFree == TRUE
\* spec/keys.md §11 Encrypting under, Blocked's departure clause: "own" (a
\* departure of the node itself holds back none of its encrypting: the
\* departed party is the node, which holds the epoch already), "secret" (every
\* known departure counts), "role" (rejected: as "secret", but only for an
\* thing the node holds a role on as it sees it; D0_gone fails: a node that
\* left h out while a member re-seals it at the same keyset once gone)
Judge == "own"
\* TRUE: a node follows a thing only while it holds a role on it (it syncs
\* its unit), and learns an epoch of holder h under a target l's unit
\* only once a node reading h and holding l's newest epoch logged it there
\* (h's keysets go under l as evidence, wrapped under l's newest epoch); FALSE:
\* learning is as Vis says
Follow == FALSE
\* spec/sync-status.md \S 4 Stranded: a node stranded on l (no current epoch
\* of l whose secret it holds) reading l through holder h reports it
\* with h's current keysets (its keys.0 commits), so l's writers learn them
\* (with Follow); FALSE: the report carries none
Notice == TRUE
\* issues/waits-on-a-designated-node.md: TRUE: a Stranded report reaches
\* every node following l (relayed: a peer that will not re-seal logs the
\* holder's keysets under l); FALSE: l's writers only
Relay == FALSE
\* ... TRUE: any holder of a holding a current epoch re-seals a current
\* holder of a at that epoch, at the keyset Seal gives (reader boxing);
\* FALSE: only a node that may rotate a
ReaderSeal == FALSE
\* nodes owed no fairness: each may stop for good at any point (gone); the
\* liveness properties speak of the others
Absent == {}
\* hostile readers: each puts boxes at current epochs of a thing it holds, to
\* any party, at any keyset of it the node knows (HostileBox)
Hostile == {}
\* "rule": such a box is valid only to a holder of the thing not removed at
\* its point (which follows its epoch's rotation: ep[e].knows), and counts
\* only at a key no box by a node that may rotate fills, and only while the
\* thing left out at a current keyset of its holder (OutAt) is not; "nohold":
\* the first condition off; "noprec": the second; "noout": the third (negative
\* controls)
HostileRule == "rule"
\* the most boxes the hostile readers put, in all (the state space)
MaxHostile == 2
\* spec/keys.md \S 11 Encrypting under: a keyset whose secret the node lacks
\* and whose bodies all precede a departure it knows is blocked (Before);
\* FALSE: an epoch whose secret the node lacks is not judged
Order == TRUE
\* spec/keys.md \S 12 Holders, Destroyed: a destroyed thing holds no
\* keys and nobody stands in its place: no node boxes it, and a box to it at a
\* current epoch is a departure (a rotation follows, as at a removal); FALSE: a
\* destroyed thing is boxed as any other (the negative control: its holders
\* keep reading what it held a role on)
NoKeys == TRUE

DK(d) == [t |-> "d", d |-> d, k |-> 0]
KK(k) == [t |-> "k", d |-> "", k |-> k]
Idx(a) == CHOOSE i \in 1..Len(ActSeq) : ActSeq[i] = a
InitKey(h) == IF h \in Acts THEN KK(Idx(h)) ELSE DK(h)

VARIABLES ep,     \* epochs: [act, n, par, by, bx, hist, knows, forged, race, out, pf (box records), bog];
                  \* a box: [h, key, by (its sealer)]
          rs,     \* re-seal boxes: [e, h, key, by]
          ha,     \* history adds: <<e, f>>: an entry at epoch e carries f
                  \* (held by every node at once: an add is learned like any
                  \* commit, and its order of arrival matters to nothing)
          kn,     \* kn[x]: epoch commits x holds
          krs,    \* krs[x]: re-seal commits x holds
          wr,     \* content: [a, e, w, p1..p5] (p: premises held)
          kg,     \* kg[x]: grants x holds (rule 4)
          pl,     \* removals logged under a unit <<dep, unit>>: the
                  \* thing's own, or in the stub of a holder on its chain
          kpl,    \* kpl[x]: logged removals x holds
          done,   \* removals made
          dst,     \* destroyed things
          evd,    \* Eager pairs, Forgers, Bogus and Rogue used
          nw
vars == <<ep, rs, ha, kn, krs, wr, kg, pl, kpl, done, evd, nw, dst>>
\* the true key holders (every grant held; removed grants end theirs; a
\* destroyed thing none), for the properties
KeyAct(a) == (KeyIn(GNow(done), a) \cap Acts) \ dst
KClos(h) == Fix(LAMBDA S : S \cup UNION {KeyAct(b) : b \in S}, KeyAct(h))

Ids == DOMAIN ep
\* made by an honest rotator (not a forgery)
Honest(e) == ~ep[e].forged
\* what e lists, transitively, through honest keysets (ground truth, for
\* the properties)
RECURSIVE AncH(_)
AncH(e) == LET ps == {p \in ep[e].par : Honest(p)} IN ps \cup UNION {AncH(p) : p \in ps}

\* (Travel) the removals keyset e carries: of a writer of e's thing through
\* holders, or of an admin, from e's thing or below it, that e's
\* rotator held
WDep(dp) == (\E v \in Via : v[1] = dp[1]) \/ <<dp[2], dp[1]>> \in Adm
Carried(e) == IF ~Travel THEN {} ELSE
  {dp \in ep[e].kw : WDep(dp) /\ (dp[2] = ep[e].act \/ dp[2] \in HClos(ep[e].act))}
Known(x) == UNION {ep[e].knows \cup Carried(e) : e \in kn[x]} \cup {p[1] : p \in kpl[x]}
\* the things x holds a role on, as x sees it: directly, or through a holder
\* thing, by a grant it knows no removal of
RmKnown(x, h, a) == \E dp \in Known(x) : dp[1] = h /\ dp[2] = a
RoleSet(x) == Fix(LAMBDA S : S \cup {a \in Acts : \E g \in S \cap ActHolders(a) : ~RmKnown(x, g, a)},
                  {a \in Acts : x \in Holders(a) /\ ~RmKnown(x, x, a)})
Syncs(x, l) == <<x, l>> \notin NoSync
Vis(x, c) == Syncs(x, c) \/ \E l \in Acts : Syncs(x, l) /\ c \in ActHolders(l)
Through(w, a) == <<w, a>> \in Via
\* a Rogue node writes its holder through holders too
ThroughV(w, a) == Through(w, a) \/ \E q \in Rogue : q[1] = w /\ q[2] = a
\* x knows w (or a thing w holds directly) left a or a thing holding a
OffPath(x, w, a) == \E dp \in Known(x) : (dp[1] = w \/ (ActDep(dp) /\ w \in Holders(dp[1])))
                                         /\ dp[2] \in HClos(a) \cup {a}
\* a forged keyset is invalid where its forger's removal is known; a rotation
\* by a writer through holders where its removal from one is known
Valid(x, k) == /\ ~ep[k].forged \/ ~\E dp \in Known(x) : dp[1] = ep[k].by /\ dp[2] = ep[k].act
               /\ ~(ThroughV(ep[k].by, ep[k].act) /\ OffPath(x, ep[k].by, ep[k].act))
\* what k lists, transitively, through keysets valid at x only (a forged
\* keyset lists every keyset made: descent through it proves nothing)
RECURSIVE AncV(_, _)
AncV(x, k) == LET ps == {p \in ep[k].par : Valid(x, p)} IN ps \cup UNION {AncV(x, p) : p \in ps}
KOf(x, a) == {e \in kn[x] : ep[e].act = a /\ Valid(x, e)}
\* the established ones
Est(x, a) == KOf(x, a)
\* a thing with derived epochs x holds no own epoch of: x derives it from its mint admin
DerivedAt(x, a) == a \in DerivedActs /\ KOf(x, a) = {}
Cur(x, a) == {e \in Est(x, a) : ~\E f \in Est(x, a) : e \in AncV(x, f)}
Newer(e, f) == ep[e].n > ep[f].n \/ (ep[e].n = ep[f].n /\ e > f)
Newest(S) == CHOOSE e \in S : \A f \in S \ {e} : Newer(e, f)
NewestV(x, a) == Newest(Cur(x, a))
\* key access over the grants x holds, less grants for keys x knows removed
KH(x, a) == KeyIn(kg[x] \ {<<dp[2], dp[1]>> : dp \in {q \in Known(x) : ActDep(q)}}, a)
MemD(x, a, extra) == KH(x, a) \ {dp[1] : dp \in {q \in Known(x) \cup extra : q[2] = a}}
\* the holders x boxes for a: no destroyed one (NoKeys)
MemV(x, a, extra) == IF NoKeys THEN MemD(x, a, extra) \ dst ELSE MemD(x, a, extra)

RsBox(r) == [h |-> r.h, key |-> r.key, by |-> r.by]
\* "mark": the keysets of h a rotation of a left h out at (blocked there),
\* recorded in it, at a's current epochs
OutAt(x, a, h) == {q[2] : q \in {p \in UNION {ep[e].out : e \in Cur(x, a)} : p[1] = h}}
\* a box by a node that may rotate the thing (a rotation's, a writer's re-seal)
\* fills its key; a reader's counts only at a key none fills, its holder not
\* left out at a current keyset of its own (HostileRule; spec/keys.md \S 4
\* Reader boxes)
ByRot(r) == r.by \in Learners /\ (<<ep[r.e].act, r.by>> \in Adm \/
                                  (Through(r.by, ep[r.e].act) /\ ~OffPath(r.by, r.by, ep[r.e].act)))
Counts(x, r) == \/ HostileRule = "noprec" \/ ByRot(r)
                \/ /\ ~\E b \in ep[r.e].bx : b.h = r.h
                   /\ ~\E q \in krs[x] : q.e = r.e /\ q.h = r.h /\ ByRot(q)
                   /\ HostileRule = "noout" \/ OutAt(x, ep[r.e].act, r.h) \cap Cur(x, r.h) = {}
BoxesAt(x, e) == IF <<x, ep[e].act>> \in BoxBlind THEN {} ELSE
                    ep[e].bx \cup {RsBox(r) : r \in {q \in krs[x] : q.e = e /\ Counts(x, q)}}
AllBoxesAt(e) == ep[e].bx \cup {RsBox(r) : r \in {q \in rs : q.e = e}}
\* a box of a's epoch to a destroyed thing: a departure no epoch covers (NoKeys)
GoneBox(x, k) == NoKeys /\ \E b \in BoxesAt(x, k) : b.h \in dst
\* a box to a party holding no role on the thing, or that the epoch's own
\* rotation names removed: a departure no epoch covers (spec/keys.md \S 10
\* box departure; honest boxes never make one)
BoxDep(x, k) == \E b \in BoxesAt(x, k) :
                  LET g == IF b.key.t = "d" THEN b.key.d ELSE b.h
                  IN g \notin Holders(ep[k].act) \/ \E dp \in ep[k].knows : dp[1] = g

\* epochs whose secret node d gets from boxes BX over commits ids and the
\* history adds H
SecOf(d, BX(_), ids, H) ==
  Fix(LAMBDA S : S \cup {e \in ids : \E b \in BX(e) :
                            (b.key.t = "d" /\ b.key.d = d) \/ (b.key.t = "k" /\ b.key.k \in S)}
                   \cup UNION {ep[f].hist : f \in S \cap ids}
                   \cup {p[2] : p \in {q \in H : q[1] \in S}}, {e \in ids : ep[e].by = d})
Sec(x) == SecOf(x, LAMBDA e : BoxesAt(x, e), kn[x], ha)
ReachD(d) == SecOf(d, AllBoxesAt, Ids, ha)
\* a removed party's nodes: a node, or a thing's direct nodes
NodesOf(p) == IF p \in Acts THEN Holders(p) \ Acts ELSE {p}
ReachP(p) == UNION {ReachD(d) : d \in NodesOf(p)}
\* the derived secrets of thing t at x: its mint admin's epochs x
\* holds, and those t's history boxes hand on
DSec(S, t) == {e \in S : ep[e].act = MintAdmOf(t)} \cup UNION {ep[f].dhist : f \in {g \in S : ep[g].act = t}}
\* content c opens with secrets S
Opens(S, c) == IF c.der THEN c.e \in DSec(S, c.a) ELSE c.e \in S

\* rule 4: an epoch of a boxing a thing with no key access to a (x's view)
Keyless(x, k) == \E b \in BoxesAt(x, k) : b.h \in Acts /\ b.h \notin KH(x, ep[k].act) \cup MemV(x, ep[k].act, {})
StaleK(x, k) == k \in kn[x] /\ (~Valid(x, k) \/ Keyless(x, k)
                                \/ \E j \in KOf(x, ep[k].act) : k \in AncV(x, j))
\* k (named by rotation e's proof) is a keyset x held before e: initial
\* keysets precede every rotation; a backdated rotation follows none
Prior(x, k, e) == k \in kn[x] /\ (k <= Len(ActSeq) \/ (k < e /\ ep[e].bog # "back"))
StaleAt(x, e) == \/ \E b \in BoxesAt(x, e) : b.key.t = "k" /\ StaleK(x, b.key.k)
                 \/ AsOf /\ \E k \in ep[e].pf : ~Prior(x, k, e) /\ KOf(x, ep[k].act) # {}
\* an epoch whose secret x lacks covers nothing (its history box is closed)
Covers(x, e, a) == \A dp \in Known(x) : dp[2] = a => (e \in Sec(x) /\ dp \in ep[e].knows)
IsAdm(x, a) == x \in Learners /\ <<a, x>> \in Adm
\* Judge "role": x judges the epochs of thing h only while it holds a role on h
Judged(x, h) == Judge # "role" \/ h \in RoleSet(x) \/ IsAdm(x, h)
\* e covers the departures from a x knows, x's own aside under Judge "own"
CoversBlk(x, e, a) == \A dp \in Known(x) : (dp[2] = a /\ ~(Judge = "own" /\ dp[1] = x)) =>
                        (e \in Sec(x) /\ dp \in ep[e].knows)
\* Order: an epoch whose secret x lacks is judged by order: one made before a
\* departure from its thing x knows (other than its own) cannot cover it (its
\* rotator held nothing ordered after it); the model's order is the order of
\* making, so a concurrent keyset made after the removal without knowing it
\* is not caught: it is sealed to (spec/keys.md \S 12 Sealing)
Before(x, k) == \E dp \in Known(x) : /\ dp[2] = ep[k].act /\ dp \notin ep[k].at
                                     /\ ~(Judge = "own" /\ dp[1] = x) /\ Judged(x, ep[k].act)
\* epochs x may not encrypt under, of those whose secret it holds: missing a
\* departure it knows; for an admin, stale or keyless; boxing a thing at
\* one (sealing there was encrypting under it), any depth: for an admin
\* (Walk "rotator") or for any holder of the secret; one rule for sealing a
\* holder at a keyset (Rotate, Reseal) and for encrypting under an epoch
\* (Write, a rotation due, a history add)
Blocked(x) ==
  LET sx == Sec(x)
  IN Fix(LAMBDA S : S \cup {k \in sx : (Walk # "rotator" \/ IsAdm(x, ep[k].act)) /\
                                     \E b \in BoxesAt(x, k) : b.key.t = "k" /\ b.key.k \in S},
         {k \in sx : \/ ~CoversBlk(x, k, ep[k].act) /\ Judged(x, ep[k].act)
                     \/ IsAdm(x, ep[k].act) /\ (StaleAt(x, k) \/ Keyless(x, k))
                     \/ GoneBox(x, k) \/ BoxDep(x, k)}
         \cup {k \in kn[x] \ sx : Order /\ Before(x, k)})

Anchors(x, a, h) ==
  {k \in Named({b \in UNION {BoxesAt(x, e) : e \in Cur(x, a)} : b.h = h}) :
     k \in kn[x] /\ Valid(x, k)}
SealSet(x, a, h) ==
  {k \in KOf(x, h) : ~StaleK(x, k) /\
                     (\A q \in Anchors(x, a, h) : q = k \/ q \in AncV(x, k)) /\
                     \A q \in OutAt(x, a, h) : q \in AncV(x, k)}
\* no held valid keyset of h, tainted or not, is or descends from every anchor
Forked(x, a, h) == Anchors(x, a, h) # {} /\ ~\E k \in KOf(x, h) : \A q \in Anchors(x, a, h) : q = k \/ q \in AncV(x, k)
\* the keyset x seals thing h at for a (0: none, h is left out)
SealK(x, a, h) == IF SealSet(x, a, h) = {} THEN 0 ELSE Newest(SealSet(x, a, h))

\* boxes of a to holders hs add blind ones only within MaxBlind
Blinds == UNION {{<<e, b.h>> : b \in {c \in AllBoxesAt(e) : c.h \in Acts \ KeyIn(GNow(done), ep[e].act)}} :
                 e \in Ids}
BlindOK(a, hs) == (hs \cap Acts) \ KeyIn(GNow(done), a) # {} => Cardinality(Blinds) < MaxBlind

\* a rotation of a by x would box a thing whose anchors fork (the build seals
\* it jointly, Joint.tla; not made here: a subset of the build's behaviours)
\* ("wait": or leave out one at a blocked keyset that x may not rotate)
Waits(x, a, extra) == \E h \in MemV(x, a, extra) \cap Acts :
  \/ SealK(x, a, h) = 0 /\ Forked(x, a, h)
  \/ Walk = "wait" /\ SealK(x, a, h) \in Blocked(x) /\ ~(IsAdm(x, h) \/ (Through(x, h) /\ ~OffPath(x, x, h)))

Rotate(x, a, extra, race) ==
  LET lo(h) == h \in Acts /\
               (SealK(x, a, h) = 0 \/ SealK(x, a, h) \in Blocked(x))
      seal(h) == IF h \in Acts THEN KK(SealK(x, a, h)) ELSE DK(h)
      boxed == {g \in MemV(x, a, extra) : ~lo(g)}
      new == [act |-> a,
              n |-> IF Est(x, a) = {} THEN 1 ELSE 1 + ep[NewestV(x, a)].n,
              \* (it lists its current epochs: the established ones)
              par |-> Est(x, a),
              by |-> x,
              bx |-> {[h |-> h, key |-> seal(h), by |-> x] :
                        h \in boxed},
              pf |-> {SealK(x, a, h) : h \in boxed \cap Acts},
              hist |-> {e \in Sec(x) : ep[e].act = a},
              dhist |-> IF a \in DerivedActs THEN DSec(Sec(x), a) ELSE {},
              knows |-> {dp \in Known(x) \cup extra : dp[2] = a},
              forged |-> FALSE,
              race |-> race,
              at |-> done \cup extra,
              kw |-> {dp \in (Known(x) \cup extra) \cap Deps : WDep(dp)},
              bog |-> "",
              \* "mark": each thing left out, at its blocked Seal keyset or
              \* the marks it was left out at before
              out |-> IF Walk # "mark" THEN {} ELSE
                      UNION {{<<h, k>> : k \in ({SealK(x, a, h)} \cap Blocked(x)) \cup OutAt(x, a, h)} :
                               h \in {g \in MemV(x, a, extra) : lo(g)}}]
  IN /\ ~Waits(x, a, extra)
     /\ BlindOK(a, {b.h : b \in new.bx})
     /\ ep' = Append(ep, new)
     /\ kn' = [kn EXCEPT ![x] = @ \cup {Len(ep) + 1}]

Init ==
  /\ ep = [i \in 1..Len(ActSeq) |->
             [act |-> ActSeq[i], n |-> 0, par |-> {}, by |-> "",
              bx |-> {[h |-> h, key |-> InitKey(h), by |-> ""] :
                        h \in {g \in KeyIn(GAll, ActSeq[i]) : <<ActSeq[i], g>> \notin GLate}},
              hist |-> {},
              dhist |-> IF ActSeq[i] \in DerivedActs THEN {Idx(MintAdmOf(ActSeq[i]))} ELSE {},
              knows |-> {}, forged |-> FALSE, race |-> FALSE, out |-> {},
              pf |-> {Idx(h) : h \in {g \in KeyIn(GAll, ActSeq[i]) \cap Acts : <<ActSeq[i], g>> \notin GLate}},
              bog |-> "", at |-> {}, kw |-> {}]]
  /\ rs = {}
  /\ ha = {}
  /\ kn = [x \in Learners |-> {i \in 1..Len(ActSeq) : <<x, ActSeq[i]>> \notin Unaware}]
  /\ krs = [x \in Learners |-> {}]
  /\ wr = {}
  /\ kg = [x \in Learners |-> {g \in GAll : <<x, g>> \notin Hidden}]
  /\ pl = {}
  /\ kpl = [x \in Learners |-> {}]
  /\ done = {}
  /\ dst = {}
  /\ evd = {}
  /\ nw = 0

Writer(x, a) == IsAdm(x, a) \/ (x \in Learners /\ Through(x, a) /\ ~OffPath(x, x, a))
\* possession: a writer through holders seals one at a keyset it opens
Possess(x, a) == ~Possession \/ IsAdm(x, a) \/
                 \E h \in ActHolders(a) : SealK(x, a, h) \in Sec(x)

\* y may rotate a, as x sees it
MayRot(x, y, a) == IsAdm(y, a) \/ (y \in Learners /\ Through(y, a) /\ ~OffPath(x, y, a))
\* a rotation due: the newest
\* epoch blocked, or any current epoch (held or not) not covering a known
\* departure, with a stale box, or boxing a keyless holder
OtherDue(x, a) ==
  LET e == NewestV(x, a)
  IN \/ e \in Blocked(x)
     \/ \E f \in Cur(x, a) : (IF f \in Sec(x) THEN ~Covers(x, f, a) ELSE Before(x, f)) \/ StaleAt(x, f)
     \/ \E f \in Cur(x, a) : Keyless(x, f) \/ GoneBox(x, f) \/ BoxDep(x, f)
\* a thing given random epochs: x wrote it under a derived secret
\* that no history of a current epoch carries (x lacked the own-secrets
\* rotation when it wrote): it is a current epoch beside the own ones, merged
DerivedDue(x, a) == \E c \in wr : c.w = x /\ c.a = a /\ c.der /\
                       c.e \notin UNION {ep[f].dhist : f \in Cur(x, a)}
\* no current secret is needed: any secret of a to wrap the commit under
NeedRot(x, a) ==
  /\ a \notin dst /\ Writer(x, a) /\ Possess(x, a) /\ Est(x, a) # {}
  /\ \E f \in Sec(x) : ep[f].act = a
  /\ OtherDue(x, a) \/ DerivedDue(x, a)
\* x lacks an epoch of a some node made: a rotation now may fork
Racing(x, a) == \E f \in Ids : ep[f].act = a /\ Honest(f) /\ f \notin kn[x]

Remove(dp) ==
  /\ dp \notin done /\ dp[2] \notin dst
  /\ IsAdm(dp[3], dp[2])
  /\ \/ /\ Len(ep) < MaxE
        /\ Rotate(dp[3], dp[2], {dp}, FALSE)
        \* the remover logs it in the stub of dp[2] under each unit it syncs that
        \* dp[2] holds a role on; logged removals only judge writers through holder
        \* things (none: left out, a smaller state space)
        /\ pl' = IF Via = {} THEN pl
                ELSE pl \cup {<<dp, l>> : l \in {l2 \in Acts : dp[2] \in HClos(l2) /\ Syncs(dp[3], l2)}}
        /\ UNCHANGED kpl
     \* written without its rotation (any removal: a superset of the built
     \* cases, a self-removal, Authority failing), learned under
     \* the thing's unit
     \/ /\ pl' = pl \cup {<<dp, dp[2]>>}
        /\ kpl' = [kpl EXCEPT ![dp[3]] = @ \cup {<<dp, dp[2]>>}]
        /\ UNCHANGED <<ep, kn>>
  /\ done' = done \cup {dp}
  /\ UNCHANGED <<kg, rs, krs, ha, wr, evd, nw, dst>>

EagerRot(p) ==
  /\ p \notin evd /\ p[2] \notin dst /\ Len(ep) < MaxE /\ Writer(p[1], p[2]) /\ Possess(p[1], p[2])
  /\ Rotate(p[1], p[2], {}, FALSE)
  /\ evd' = evd \cup {p}
  /\ UNCHANGED <<kg, rs, krs, ha, wr, done, nw, dst, pl, kpl>>

\* q = <<node, thing, how>> in Bogus: the node's unprompted rotation (no
\* possession needed: its proofs are not judged) sealing and proving each holder
\* thing it boxes at a keyset no node holds ("made": one more epoch per holder
\* thing, by the node, learned by nobody) or, backdated, at the holder's
\* newest valid keyset it knows ("back")
BogusRot(q) ==
  LET d == q[1]
      a == q[2]
      hs == MemV(d, a, {}) \cap Acts
      ds == MemV(d, a, {}) \ Acts
      seq == CHOOSE s \in [1..Cardinality(hs) -> hs] : \A i, j \in DOMAIN s : i < j => s[i] # s[j]
      mk(h) == IF q[3] = "made" THEN Len(ep) + CHOOSE i \in DOMAIN seq : seq[i] = h ELSE NewestV(d, h)
      e == Len(ep) + (IF q[3] = "made" THEN Cardinality(hs) ELSE 0) + 1
      made == [i \in 1..Cardinality(hs) |->
                 [act |-> seq[i], n |-> 99, par |-> {}, by |-> d, bx |-> {}, hist |-> {}, dhist |-> {},
                  knows |-> {}, forged |-> FALSE, race |-> FALSE, out |-> {}, pf |-> {},
                  bog |-> "made", at |-> done, kw |-> {}]]
      rot == [act |-> a, n |-> 1 + ep[NewestV(d, a)].n, par |-> Est(d, a), by |-> d,
              bx |-> {[h |-> h, key |-> DK(h), by |-> d] : h \in ds} \cup {[h |-> h, key |-> KK(mk(h)), by |-> d] : h \in hs},
              pf |-> {mk(h) : h \in hs},
              hist |-> {f \in Sec(d) : ep[f].act = a}, dhist |-> {},
              knows |-> {dp \in Known(d) : dp[2] = a}, forged |-> FALSE, race |-> FALSE,
              out |-> {}, bog |-> IF q[3] = "back" THEN "back" ELSE "", at |-> done, kw |-> {}]
  IN /\ q \in Bogus /\ q \notin evd /\ a \notin dst /\ e <= MaxE /\ Writer(d, a) /\ Est(d, a) # {}
     /\ q[3] = "back" => \A h \in hs : Cur(d, h) # {}
     /\ ep' = (IF q[3] = "made" THEN ep \o made ELSE ep) \o <<rot>>
     /\ kn' = [kn EXCEPT ![d] = @ \cup {e}]
     /\ evd' = evd \cup {q}
     /\ UNCHANGED <<kg, rs, krs, ha, wr, done, nw, dst, pl, kpl>>

\* q = <<d, h, a>> in Rogue (the removed member rotating the holder
\* itself): d rotates h past every honest keyset of h made so far, sealing
\* h's holders at the newest keyset it opens, then rotates a sealing h
\* there; acting whatever d knows, its rotations valid where its removal is
\* not known
RogueRot(q) ==
  LET d == q[1]
      h == q[2]
      a == q[3]
      hk == {e \in Ids : ep[e].act = h /\ Honest(e) /\ ep[e].bog = ""}
      own(g) == Newest(KOf(d, g) \cap Sec(d))
      gs == MemV(d, h, {}) \cap Acts
      k == Len(ep) + 1
      rh == [act |-> h, n |-> 1 + ep[Newest(hk)].n, par |-> hk, by |-> d,
             bx |-> {[h |-> g, key |-> DK(g), by |-> d] : g \in MemV(d, h, {}) \ Acts}
                    \cup {[h |-> g, key |-> KK(own(g)), by |-> d] : g \in gs},
             pf |-> {own(g) : g \in gs},
             hist |-> {f \in Sec(d) : ep[f].act = h}, dhist |-> {},
             knows |-> {}, forged |-> FALSE, race |-> FALSE,
             out |-> {}, bog |-> "", at |-> done, kw |-> {}]
      ra == [act |-> a, n |-> 1 + ep[NewestV(d, a)].n, par |-> Est(d, a), by |-> d,
             bx |-> {[h |-> g, key |-> DK(g), by |-> d] : g \in MemV(d, a, {}) \ Acts}
                    \cup {[h |-> h, key |-> KK(k), by |-> d]}
                    \cup {[h |-> g, key |-> KK(SealK(d, a, g)), by |-> d] :
                            g \in {g2 \in (MemV(d, a, {}) \cap Acts) \ {h} : SealK(d, a, g2) # 0}},
             pf |-> {k},
             hist |-> {f \in Sec(d) : ep[f].act = a}, dhist |-> {},
             knows |-> {}, forged |-> FALSE, race |-> FALSE,
             out |-> {}, bog |-> "", at |-> done, kw |-> {}]
  IN /\ q \in Rogue /\ q \notin evd /\ Len(ep) + 2 <= MaxE /\ Est(d, a) # {}
     /\ hk # {} /\ \A g \in gs : KOf(d, g) \cap Sec(d) # {}
     /\ ep' = ep \o <<rh, ra>>
     /\ kn' = [kn EXCEPT ![d] = @ \cup {k, k + 1}]
     /\ evd' = evd \cup {q}
     /\ UNCHANGED <<kg, rs, krs, ha, wr, done, nw, dst, pl, kpl>>

\* a derived-write merge alone, racing, only within MaxRace
ForcedRot(x, a) ==
  /\ Len(ep) < MaxE /\ NeedRot(x, a)
  /\ LET race == ~OtherDue(x, a) /\ Racing(x, a)
     IN /\ race => Cardinality({e \in Ids : ep[e].race}) < MaxRace
        /\ Rotate(x, a, {}, race)
  /\ UNCHANGED <<kg, rs, krs, ha, wr, done, evd, nw, dst, pl, kpl>>

Forge(d) ==
  /\ d \in Forgers /\ <<d, "forge">> \notin evd /\ Len(ep) < MaxE
  /\ \E dp \in done :
       /\ dp[1] = d /\ <<dp[2], d>> \in Adm /\ dp[2] \notin dst
       /\ LET ms == {e \in Ids : ep[e].act = dp[2] /\ Honest(e)}
          IN ep' = Append(ep, [act |-> dp[2],
                               n |-> 1 + ep[Newest(ms)].n,
                               par |-> ms, by |-> d,
                               bx |-> {[h |-> d, key |-> DK(d), by |-> d]},
                               hist |-> {}, dhist |-> {}, knows |-> {}, forged |-> TRUE, race |-> FALSE, out |-> {}, pf |-> {}, bog |-> "", at |-> done, kw |-> {}])
  /\ evd' = evd \cup {<<d, "forge">>}
  /\ UNCHANGED <<kg, rs, kn, krs, ha, wr, done, nw, dst, pl, kpl>>


\* named keysets come along where x sees their thing (carried)
VisNamed(x, bs) == {k \in Named(bs) : Vis(x, ep[k].act) /\ ep[k].act \notin dst /\ ep[k].bog # "made"}

\* x may learn epoch e (Follow: under its thing's unit while it holds a role
\* there; under a target's, once logged there by a reader of e's thing holding
\* the target's newest epoch)
LoggedAt(e, l) == \E y \in Learners : e \in kn[y] /\ ep[e].act \in RoleSet(y) /\ l \in RoleSet(y) /\
                                     Cur(y, l) # {} /\ NewestV(y, l) \in Sec(y)
\* y is stranded on l: it follows l and holds no secret of its current epochs
Stranded(y, l) == l \in RoleSet(y) /\ Syncs(y, l) /\ Cur(y, l) # {} /\ Cur(y, l) \cap Sec(y) = {}
\* (Notice) a stranded y reading l through h reports h's current keysets to
\* l's writers
Reported(x, e) == \E l \in Acts : (Writer(x, l) \/ (Relay /\ l \in RoleSet(x) /\ Syncs(x, l))) /\
                    ep[e].act \in ActHolders(l) /\
                    \E y \in Learners : Stranded(y, l) /\ ep[e].act \in RoleSet(y) /\ e \in Cur(y, ep[e].act)
VisE(x, e) ==
  IF ~Follow THEN Vis(x, ep[e].act) ELSE
  LET h == ep[e].act
  IN \/ Syncs(x, h) /\ h \in RoleSet(x)
     \/ \E l \in RoleSet(x) : Syncs(x, l) /\ h \in ActHolders(l) /\ LoggedAt(e, l)
     \/ Notice /\ Reported(x, e)

Learn(x, e) ==
  /\ e \in Ids /\ e \notin kn[x] /\ VisE(x, e) /\ ep[e].act \notin dst /\ ep[e].bog # "made"
  /\ \/ kn' = [kn EXCEPT ![x] = @ \cup {e} \cup VisNamed(x, ep[e].bx)]
     \/ /\ Late
        /\ kn' = [kn EXCEPT ![x] = @ \cup {e}]
     \/ /\ Split /\ \E l \in Acts : Syncs(x, l) /\ ep[e].act \in ActHolders(l)
        /\ kn' = [kn EXCEPT ![x] = @ \cup {e}]
  /\ UNCHANGED <<kg, ep, rs, krs, ha, wr, done, evd, nw, dst, pl, kpl>>

LearnRs(x, r) ==
  /\ r \in rs /\ r \notin krs[x] /\ Vis(x, ep[r.e].act) /\ ep[r.e].act \notin dst
  /\ krs' = [krs EXCEPT ![x] = @ \cup {r}]
  /\ kn' = [kn EXCEPT ![x] = @ \cup VisNamed(x, {r})]
  /\ UNCHANGED <<kg, ep, rs, ha, wr, done, evd, nw, dst, pl, kpl>>

LearnG(x, g) ==
  /\ g \in GAll \ kg[x]
  /\ kg' = [kg EXCEPT ![x] = @ \cup {g}]
  /\ UNCHANGED <<ep, rs, kn, krs, ha, wr, done, evd, nw, dst, pl, kpl>>

LearnPl(x, p) ==
  /\ p \in pl /\ p \notin kpl[x] /\ Syncs(x, p[2])
  /\ kpl' = [kpl EXCEPT ![x] = @ \cup {p}]
  /\ UNCHANGED <<kg, ep, rs, kn, krs, ha, wr, done, evd, nw, dst, pl>>

\* x logs dp under unit l: dp is a role entry of dp[2], a holder on l's
\* chain, so in dp[2]'s stub in l's unit (spec/sync-set.md \S 2 Stubs;
\* spec/sync-judgement.md \S 3 required set). The stub carries every role
\* entry of dp[2]; the model logs only the removals of authors of epochs of l,
\* the ones a judgement under l reads (the rest only add states)
LogAtOK(x, dp, l) ==
  /\ x # dp[1] /\ Syncs(x, l) /\ dp \in Known(x) /\ dp[2] \in HClos(l)
  /\ <<dp, l>> \notin pl
  /\ \E e \in kn[x] : ep[e].act = l /\ ep[e].by = dp[1]
LogAt(x, dp, l) ==
  /\ LogAtOK(x, dp, l)
  /\ pl' = pl \cup {<<dp, l>>}
  /\ kpl' = [kpl EXCEPT ![x] = @ \cup {<<dp, l>>}]
  /\ UNCHANGED <<kg, ep, rs, kn, krs, ha, wr, done, evd, nw, dst>>

\* a re-seal of holder h (a node at its key, a thing at its Seal keyset)
Reseal(x, a, h) ==
  /\ a \notin dst /\ (Writer(x, a) \/ (ReaderSeal /\ a \in RoleSet(x))) /\ h \in MemV(x, a, {})
  /\ \E e \in Cur(x, a) \cap Sec(x) :
       /\ CarryFree \/ (Covers(x, e, a) /\ e \notin Blocked(x))
       /\ ~\E b \in BoxesAt(x, e) : b.h = h
       /\ LET k == IF h \in Acts THEN SealK(x, a, h) ELSE 0
              r == [e |-> e, h |-> h, key |-> IF h \in Acts THEN KK(k) ELSE DK(h),
                    by |-> x]
          IN /\ h \in Acts => k # 0 /\ k \notin Blocked(x)
             /\ BlindOK(a, {h})
             /\ rs' = rs \cup {r}
             /\ krs' = [krs EXCEPT ![x] = @ \cup {r}]
  /\ UNCHANGED <<kg, ep, kn, ha, wr, done, evd, nw, dst, pl, kpl>>

\* a hostile reader x boxes party g at a's current epoch e it holds, at any
\* keyset of g it knows (a node: its key), within MaxHostile; valid ("rule", "noprec") only to
\* a holder of a its epoch's rotation does not name removed
HostileBox(x, a, e, g) ==
  /\ x \in Hostile /\ a \notin dst /\ a \in RoleSet(x) /\ e \in Cur(x, a) \cap Sec(x)
  /\ g # x /\ Cardinality({q \in rs : q.by \in Hostile}) < MaxHostile
  /\ HostileRule = "nohold" \/ (g \in Holders(a) /\ ~\E dp \in ep[e].knows : dp[1] = g)
  /\ \E key \in IF g \in Acts THEN {KK(k) : k \in {j \in kn[x] : ep[j].act = g}} ELSE {DK(g)} :
       LET r == [e |-> e, h |-> g, key |-> key, by |-> x]
       IN /\ r \notin rs
          /\ rs' = rs \cup {r}
          /\ krs' = [krs EXCEPT ![x] = @ \cup {r}]
  /\ UNCHANGED <<kg, ep, kn, ha, wr, done, evd, nw, dst, pl, kpl>>

\* what the history entries x holds at e list, with the epoch's own
ListedAt(x, e) == ep[e].hist \cup {p[2] : p \in {q \in ha : q[1] = e}}
\* the earlier superseded secrets of e's thing x holds (a current fork's goes
\* by box and by the rotation listing it)
Carry(x, e) == {f \in Sec(x) \ Cur(x, ep[e].act) : ep[e].act = ep[f].act /\ Honest(f) /\ ep[f].n < ep[e].n}
\* x holds an earlier secret no entry at current epoch e (held, not blocked)
\* lists: a history add is due (spec/keys.md §7, History box)
AddDue(x, a, e) ==
  /\ a \notin dst
  /\ e \in Cur(x, a) \cap Sec(x) /\ Covers(x, e, a) /\ e \notin Blocked(x)
  /\ ~(Carry(x, e) \subseteq ListedAt(x, e))
HistAdd(x, a, e) ==
  /\ AddDue(x, a, e)
  /\ LET new == {<<e, f>> : f \in Carry(x, e) \ ListedAt(x, e)}
     IN ha' = ha \cup new
  /\ UNCHANGED <<kg, ep, rs, kn, krs, wr, done, evd, nw, dst, pl, kpl>>

\* the inside-member premise: x knows d left M (a holder of a) and holds a
\* keyset of M made knowing it that lists every honest keyset of M made
\* without knowing it
P2Prem(x, a, dp) ==
  /\ dp[2] \in KeyAct(a) /\ dp \in Known(x)
  /\ \A k \in Ids : (ep[k].act = dp[2] /\ Honest(k) /\ dp \notin ep[k].knows) =>
        \E j \in kn[x] : ep[j].act = dp[2] /\ Honest(j) /\ dp \in ep[j].knows /\ k \in AncH(j)

\* removals x knows from a itself or from a thing with no key path to a (a
\* node removed from a true holder falls under the member properties, p2 and p3)
NotIn(x, a) == {dp \in Known(x) : dp[2] = a \/ dp[2] \notin KClos(a)}

\* the things on key paths from h up to a, h included
Chain(a, h) == {c \in KClos(a) : c = h \/ h \in KClos(c)}

\* a departure below a holder reaches a's sealing only through that
\* thing's keysets, at any depth (spec/keys.md §12 Holders): x holds,
\* for every holder h of a, a
\* keyset of h the removed node does not open that lists every honest
\* keyset of h it opens (M's knowing keyset reached x, through h's)
Beaten(x, a, dp) ==
  /\ dp \in done /\ dp[2] \in HClos(a)
  /\ \A h \in KeyAct(a) : \E j \in kn[x] :
        /\ ep[j].act = h /\ Honest(j) /\ j \notin ReachP(dp[1])
        /\ \A k \in Ids : (ep[k].act = h /\ Honest(k) /\ k \in ReachP(dp[1])) => k \in AncH(j)
\* every node holds what it syncs, logs what it must and needs no rotation
Settled ==
  /\ \A y \in Learners :
       /\ \A e \in Ids : VisE(y, e) => e \in kn[y]
       /\ \A r \in rs : Vis(y, ep[r.e].act) => r \in krs[y]
       /\ \A p \in pl : Syncs(y, p[2]) => p \in kpl[y]
       /\ \A b \in Acts : ~NeedRot(y, b) /\ ~\E e \in Ids : AddDue(y, b, e)
  /\ ~\E y \in Learners, dp \in done, l \in Acts : LogAtOK(y, dp, l)

Write(x, a) ==
  /\ a \in WriteTo /\ a \notin dst /\ Writer(x, a) /\ nw < Writes
  /\ LET der == DerivedAt(x, a)
         ea == IF der THEN MintAdmOf(a) ELSE a
         e == NewestV(x, ea)
     IN /\ e \in Sec(x) /\ Covers(x, e, ea) /\ ~StaleAt(x, e) /\ e \notin Blocked(x)
        /\ ~Keyless(x, e)
        /\ wr' = wr \cup {[a |-> a, e |-> e, w |-> x, der |-> der,
                           p1 |-> {dp \in Known(x) : dp[2] = a},
                           p2 |-> {dp \in Deps : P2Prem(x, a, dp)},
                           p3 |-> IF {r \in rs : r.e = e} \subseteq krs[x]
                                  THEN {dp \in Deps : \A y \in Learners :
                                          IsAdm(y, a) => P2Prem(y, a, dp)}
                                  ELSE {},
                           p4 |-> IF \A y \in Learners : kg[y] = GAll
                                  THEN NotIn(x, a) ELSE {},
                           p5 |-> IF /\ \A y \in Learners : kg[y] = GAll
                                     /\ Ids \subseteq kn[x] /\ rs \subseteq krs[x]
                                  THEN NotIn(x, a) ELSE {},
                           p6 |-> IF {r \in rs : r.e = e} \subseteq krs[x]
                                  THEN {dp \in Deps : dp[1] # x /\ Beaten(x, a, dp)} ELSE {},
                           p7 |-> IF Settled THEN {dp \in done : dp[1] # x /\ dp[2] \in HClos(a)}
                                  ELSE {},
                           p8 |-> IF {r \in rs : r.e = e} \subseteq krs[x]
                                  THEN {dp \in Known(x) : dp[2] \in KClos(a) /\
                                          \A c \in Chain(a, dp[2]) :
                                            /\ {f \in Ids : ep[f].act = c /\ Honest(f)} \subseteq Sec(x)
                                            /\ Judged(x, c)}
                                  ELSE {},
                           p9 |-> {dp \in Known(x) : dp[2] \in KeyAct(a) \ {a} /\ dp[1] # x /\
                                     \A k \in Ids : (ep[k].act = dp[2] /\ Honest(k) /\ dp \in ep[k].at) => dp \in ep[k].knows},
                           p10 |-> dst \cap Holders(a),
                           p11 |-> IF {r \in rs : r.e = e} \subseteq krs[x]
                                   THEN {dp \in done : dp[1] # x /\ dp[2] \in HClos(a) /\
                                           \A h \in KeyAct(a) : (dp[2] = h \/ dp[2] \in HClos(h)) =>
                                             \E j \in kn[x] : ep[j].act = h /\ dp \in ep[j].kw}
                                   ELSE {}]}
  /\ nw' = nw + 1
  /\ UNCHANGED <<kg, ep, rs, kn, krs, ha, done, evd, dst, pl, kpl>>

\* t is destroyed (spec/history.md \S 11): its removals travel with what depends on it
\* (frozen history: logged where each node learns them)
Destroy(t) ==
  /\ t \in Destroyable /\ t \notin dst
  /\ dst' = dst \cup {t}
  /\ pl' = pl \cup {<<dp, t>> : dp \in {q \in done : q[2] = t}}
  /\ UNCHANGED <<kg, ep, rs, kn, krs, ha, wr, done, evd, nw, kpl>>

Next ==
  \/ \E t \in Destroyable : Destroy(t)
  \/ \E dp \in Deps : Remove(dp)
  \/ \E p \in Eager : EagerRot(p)
  \/ \E q \in Bogus : BogusRot(q)
  \/ \E q \in Rogue : RogueRot(q)
  \/ \E d \in Forgers : Forge(d)
  \/ \E x \in Learners, a \in Acts : ForcedRot(x, a) \/ Write(x, a)
  \/ \E x \in Learners, a \in Acts : \E h \in AllHolders : Reseal(x, a, h)
  \/ \E x \in Learners, a \in Acts, e \in Ids : HistAdd(x, a, e)
  \/ \E x \in Hostile, a \in Acts, e \in Ids, g \in AllHolders \cup Learners : HostileBox(x, a, e, g)
  \/ \E x \in Learners : (\E e \in Ids : Learn(x, e)) \/ (\E r \in rs : LearnRs(x, r))
                          \/ (\E g \in GAll : LearnG(x, g)) \/ (\E p \in pl : LearnPl(x, p))
  \/ \E x \in Learners, dp \in Deps, l \in Acts : LogAt(x, dp, l)

Fairness ==
  /\ \A x \in Learners \ Absent : WF_vars((\E e \in Ids : Learn(x, e)) \/ (\E r \in rs : LearnRs(x, r))
                                  \/ (\E g \in GAll : LearnG(x, g)) \/ (\E p \in pl : LearnPl(x, p)))
  /\ \A x \in Learners \ Absent, a \in Acts : WF_vars(\E e \in Ids : HistAdd(x, a, e))
  /\ \A x \in Learners \ Absent : WF_vars(\E dp \in Deps, l \in Acts : LogAt(x, dp, l))
  /\ \A x \in Learners \ Absent, a \in Acts : WF_vars(ForcedRot(x, a))
  /\ \A x \in Learners \ Absent, a \in Acts : WF_vars(\E h \in AllHolders : Reseal(x, a, h))

Spec == Init /\ [][Next]_vars /\ Fairness

\* ---- properties
CurMem(a) == Holders(a) \ {dp[1] : dp \in {q \in done : q[2] = a}}
\* (through key access only: under rule 4 a keyless grant reads nothing)
CurNodes(a) == UNION {CurMem(b) \ Acts : b \in {a} \cup KClos(a)}
\* the reach, for content of a, of removed party p: its nodes' (a thing's:
\* its direct nodes) that do not read a now (a thing's nodes still read
\* the thing itself and what it holds; a node removed from a holder
\* of a may read a another way, as its admin)
RD(p, a) == UNION {ReachD(d) : d \in NodesOf(p) \ CurNodes(a)}
GCur(a) == {e \in Ids : ep[e].act = a /\ Honest(e) /\
                        ~\E f \in Ids : Honest(f) /\ e \in AncH(f)}

\* a directly removed holder reads no content written by a writer that knew
NoLeakDirect == \A c \in wr : \A dp \in c.p1 : ~Opens(RD(dp[1], c.a), c)
\* a node removed from a holder M of a reads no content of a written
\* by a writer holding M's knowing keyset over every ignorant one
NoLeakMember == \A c \in wr : \A dp \in c.p2 : ~Opens(RD(dp[1], c.a), c)
\* ... where every admin of a held it (the study's "the group's writers")
\* and the writer held every re-seal box of the epoch (an ignorant boxer's
\* box it has not seen is the residual of notes/keys-holders.md, as today)
NoLeakMemberAll == \A c \in wr : \A dp \in c.p3 : ~Opens(RD(dp[1], c.a), c)
\* rule 4 with a hidden grant (a node lacking a cycle's earlier grant may
\* seal into it: spec/keys.md §12 Holders): a node removed from a or
\* from a thing with no key path to a reads no content written knowing the
\* removal once every node holds
\* every grant (p4), and the writer also holds every keyset and re-seal (p5)
NoLeakKnown == \A c \in wr : \A dp \in c.p4 : ~Opens(RD(dp[1], c.a), c)
NoLeakKnownAll == \A c \in wr : \A dp \in c.p5 : ~Opens(RD(dp[1], c.a), c)
\* removed-member writer: a node removed from a thing below a reads no
\* content of a written by a writer its removal's knowing keysets reached
\* (Beaten) ...
NoLeakBeaten == \A c \in wr : \A dp \in c.p6 : ~Opens(RD(dp[1], c.a), c)
\* ... or at least once every node has settled (the window ends at all)
NoLeakSettled == \A c \in wr : \A dp \in c.p7 : ~Opens(RD(dp[1], c.a), c)
\* the property as written (spec/permissions.md, No taking back): a node
\* removed from a thing below a reads no content of a written by a writer
\* holding, for each holder of a above the removal, a keyset whose
\* rotator knew it (and every re-seal box of its epoch); unlike NoLeakBeaten,
\* a keyset descending from the knowing one counts for nothing
NoLeakKnowing == \A c \in wr : \A dp \in c.p11 : ~Opens(RD(dp[1], c.a), c)
\* probes (expected to fail where the attack and the premise are reachable):
\* content written under a Bogus or Rogue node's epoch; content written by
\* a writer the knowing keysets reached
ProbeAttackWrite == ~\E c \in wr : ep[c.e].by \in {v[1] : v \in Via} \cup {q[1] : q \in Bogus \cup Rogue}
ProbeKnowingWrite == ~\E c \in wr : c.p11 # {}
\* a re-seal by a node that may not rotate its thing (ReaderSeal), and one
\* after c's write
ProbeReaderSeal == ~\E r \in rs : ~MayRot(r.by, r.by, ep[r.e].act)
ProbeReaderSealAfter == ~\E r \in rs : ~MayRot(r.by, r.by, ep[r.e].act) /\ \E c \in wr : c.e = r.e
\* a node removed from a thing h below a (any depth) reads no content of a
\* written by a writer that knew the removal and held every epoch of h and of
\* every thing between (Judge "role": and a role on each), and every re-seal
\* box of its epoch, whether or not they have rotated since (Blocked)
NoLeakAbove == \A c \in wr : \A dp \in c.p8 : ~Opens(RD(dp[1], c.a), c)

\* a node removed from a holder h of a reads no content of a written
\* by a writer that knew the removal, whatever secrets of h it holds, unless
\* a keyset of h made after the removal does not know it (a concurrent
\* rotation, sealed to by spec/keys.md \S 12 Sealing; Order)
NoLeakOrder == \A c \in wr : \A dp \in c.p9 : ~Opens(RD(dp[1], c.a), c)

\* a node below a destroyed holder t of a (any depth, removed or not)
\* that no longer reads a another way reads no content of a written after t's
\* destruction: access through t ends (NoKeys); one below a destroyed thing
\* deeper (below a live one) is covered only as a removal there is
DNodes(t) == UNION {Holders(b) \ Acts : b \in {t} \cup HClos(t)}
NoLeakDestroyed == \A c \in wr : \A t \in c.p10 :
                     ~Opens(UNION {ReachD(d) : d \in DNodes(t) \ CurNodes(c.a)}, c)

\* eventually every writer's next epoch is closed to every removed node
\* that no longer reaches the thing (any depth, cycles included)
Excludes == <>[](\A dp \in done : \A a \in Acts \ dst : \A x \in Learners : \A d \in NodesOf(dp[1]) :
                   (d \notin CurNodes(a) /\ IsAdm(x, a) /\ Est(x, a) # {}) => NewestV(x, a) \notin ReachD(d))
\* no lockout: every current node of a thing eventually holds every
\* current epoch of it and every epoch content was written under
CurrentOpens == <>[](\A a \in Acts \ dst : \A v \in CurNodes(a) \cap (Learners \ Absent) :
                       Syncs(v, a) => GCur(a) \subseteq Sec(v))
ReadsAll == <>[](\A c \in wr : \A v \in CurNodes(c.a) \cap (Learners \ Absent) : Syncs(v, c.a) => Opens(Sec(v), c))
\* no lockout of a holder: every admin of a eventually has a keyset to
\* seal each holder with key access at (a rotation of another role
\* would leave it out otherwise: cycle harness seed 1838)
SealsAll == <>[](\A a \in Acts \ dst : \A h \in KeyAct(a) \ dst : \A x \in Learners :
                   IsAdm(x, a) => SealK(x, a, h) # 0)
\* rotations and history adds stop within MaxE (no ping-pong)
Settles == <>[](\A x \in Learners \ Absent, a \in Acts : ~NeedRot(x, a) /\ ~\E e \in Ids : AddDue(x, a, e))
=============================================================================
