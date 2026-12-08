------------------------------- MODULE Depth0MC -------------------------------
(* Instance constants for Depth0.tla (a .cfg cannot write tuples).           *)
EXTENDS Depth0

\* holder M of A; m1 removes node D (an admin of M) from M; m2 may
\* fork M and a1 (the one admin of A) may rotate A once unprompted
mActs == <<"A", "M">>
mMem == {<<"A", "a1">>, <<"A", "M">>, <<"M", "m1">>, <<"M", "m2">>, <<"M", "D">>}
mAdm == {<<"A", "a1">>, <<"M", "m1">>, <<"M", "m2">>, <<"M", "D">>}
mLearners == {"a1", "m1", "m2"}
mDeps == {<<"D", "M", "m1">>}
mEager == {<<"m2", "M">>, <<"a1", "A">>}
mG == << <<"A", "M">> >>

\* 2-cycle X <-> Y (each a holder of the other); x1 removes D from X
cActs == <<"X", "Y">>
cMem == {<<"X", "x1">>, <<"X", "D">>, <<"X", "Y">>, <<"Y", "y1">>, <<"Y", "X">>}
cAdm == {<<"X", "x1">>, <<"Y", "y1">>}
cLearners == {"x1", "y1"}
cDeps == {<<"D", "X", "x1">>}
cEager == {<<"y1", "Y">>}
\* ... and E leaves Y at the same time
c2Mem == cMem \cup {<<"Y", "E">>}
c2Deps == cDeps \cup {<<"E", "Y", "y1">>}

\* ... and Y has a second admin y2
cyMem == cMem \cup {<<"Y", "y2">>}
cyAdm == cAdm \cup {<<"Y", "y2">>}
cyLearners == cLearners \cup {"y2"}
cyEager == {<<"y2", "Y">>}

\* 3-cycle: X holds Z's role, Z holds Y's, Y holds X's (X in Y, Y in Z, Z in X)
tActs == <<"X", "Y", "Z">>
tMem == {<<"X", "x1">>, <<"X", "D">>, <<"X", "Z">>,
         <<"Y", "y1">>, <<"Y", "X">>, <<"Z", "z1">>, <<"Z", "Y">>}
tAdm == {<<"X", "x1">>, <<"Y", "y1">>, <<"Z", "z1">>}
tLearners == {"x1", "y1", "z1"}
tDeps == {<<"D", "X", "x1">>}

\* W holds X, X <-> Y; w1 removes D from W (a departure below a cycle)
wActs == <<"W", "X", "Y">>
wMem == {<<"W", "w1">>, <<"W", "D">>, <<"X", "x1">>, <<"X", "W">>, <<"X", "Y">>,
         <<"Y", "y1">>, <<"Y", "X">>}
wAdm == {<<"W", "w1">>, <<"X", "x1">>, <<"Y", "y1">>}
wLearners == {"w1", "x1", "y1"}
wDeps == {<<"D", "W", "w1">>}
wEager == {<<"y1", "Y">>}

\* rule 4: grants in the agreed order; X holds Y first, so Y holding X gives no key access; and the reverse
gYX == << <<"Y", "X">>, <<"X", "Y">> >>
gXY == << <<"X", "Y">>, <<"Y", "X">> >>
\* under gXY, y1 (y2) does not hold the earlier grant at first: it seals Y to X
hideY1 == {<<"y1", <<"X", "Y">> >>}
hideY2 == {<<"y2", <<"X", "Y">> >>}
\* 3-cycle: X holds Y, Y holds Z first; Z holding X gives no key access;
\* x1 lacks the grant of X holding Y at first: it seals X to Z
tG == << <<"Y", "X">>, <<"Z", "Y">>, <<"X", "Z">> >>
tHide == {<<"x1", <<"Y", "X">> >>}
\* below: W holds X, X holds Y first; Y holding X gives no key access
wG == << <<"X", "W">>, <<"Y", "X">>, <<"X", "Y">> >>
\* removed-member writer: G <- X1 <- X2 <- {W, R}; b, the one admin of X1 and
\* X2, does not sync G; W writes G through X1 and X2; b removes W from X2;
\* a1 (G's admin) syncs only G (it sees X1's keys.0, never X2's commits)
rActs == <<"G", "X1", "X2">>
rMem == {<<"G", "a1">>, <<"G", "X1">>, <<"X1", "b">>, <<"X1", "X2">>,
         <<"X2", "b">>, <<"X2", "W">>, <<"X2", "R">>}
rAdm == {<<"G", "a1">>, <<"X1", "b">>, <<"X2", "b">>}
rLearners == {"a1", "b", "W", "R"}
rDeps == {<<"W", "X2", "b">>}
rVia == {<<"W", "G">>}
rNoSync == {<<"a1", "X1">>, <<"a1", "X2">>, <<"b", "G">>}
rG == << <<"G", "X1">>, <<"X1", "X2">> >>
\* ... with no other member of X2 syncing G (R absent)
r0Mem == rMem \ {<<"X2", "R">>}
r0Learners == rLearners \ {"R"}
\* ... W may rotate G once unprompted (sealing X1 at a keyset it opens)
rEagerW == {<<"W", "G">>}
\* ... or W rotates G once unprompted with proofs not judged: at a keyset of X1
\* it made up, or backdated at X1's newest keyset it knows (Bogus)
rBogusMade == {<<"W", "G", "made">>}
rBogusBack == {<<"W", "G", "back">>}
\* ... or W rotates X1 itself past X1's knowing keyset, then G (Rogue)
rRogue == {<<"W", "X1", "G">>}
\* a node blind to boxes: the rm shape under P, G holding P's role; p1, P's
\* one admin, writes P and holds G's and X1's keysets (certificates) but none
\* of their boxes, never syncing X1 or X2: it judges G's epochs by order
\* (BoxBlind)
pActs == <<"G", "X1", "X2", "P">>
pMem == r0Mem \cup {<<"P", "p1">>, <<"P", "G">>}
pAdm == rAdm \cup {<<"P", "p1">>}
pLearners == r0Learners \cup {"p1"}
pNoSync == rNoSync \cup {<<"p1", "X1">>, <<"p1", "X2">>, <<"a1", "P">>, <<"b", "P">>}
pG == rG \o << <<"P", "G">> >>
pBlind == {<<"p1", "G">>, <<"p1", "X1">>}
\* the P shape with X1 granted on G after G's first epoch (a1's re-seal is the
\* grant: Hidden), W a reader of X2 that b removes; p1 holds none of G's or
\* X1's boxes
gLearners == {"a1", "b", "p1"}
gHide == {<<"p1", <<"G", "X1">> >>}
\* ... the grant first, then the removal (as the osis repro): a grant made after
\* it by a1, which never learns X2's keysets, boxes X1 where W reads it (the
\* departure two levels down reaches a1 only as X1's keyset: spec/keys.md §12 Holders)
gGrantFirst == done' = done \/ rs # {}
\* blind box in a cycle (D0_box_ok): 3-cycle,
\* B in A, C in B, A in C; p the admin of A and B (so p holds a role on C
\* through A), q of C; p removes D from A. In order B in A, A in C, then C in
\* B closes the cycle: no key access. p lacks A in C at first, so it seals B to
\* C (a blind box) at C's keyset before it holds C's secret
bActs == <<"A", "B", "C">>
bMem == {<<"A", "p">>, <<"A", "D">>, <<"A", "B">>, <<"B", "p">>, <<"B", "C">>,
         <<"C", "q">>, <<"C", "A">>}
bAdm == {<<"A", "p">>, <<"B", "p">>, <<"C", "q">>}
bLearners == {"p", "q"}
bDeps == {<<"D", "A", "p">>}
bG == << <<"A", "B">>, <<"C", "A">>, <<"B", "C">> >>
bHide == {<<"p", <<"C", "A">> >>}
fTrue == TRUE
\* holder M of A; m1 and m2, members of M only, write A through M (Via)
\* and may rotate M and A; a1 the admin of A; no removal: forks by eager
\* rotations, keysets learned late (D0_via_*)
viActs == <<"A", "M">>
viMem == {<<"A", "a1">>, <<"A", "M">>, <<"M", "m1">>, <<"M", "m2">>}
viAdm == {<<"A", "a1">>, <<"M", "m1">>, <<"M", "m2">>}
viLearners == {"a1", "m1", "m2"}
viEager == {<<"m1", "M">>, <<"m2", "M">>, <<"m1", "A">>, <<"m2", "A">>}
viVia == {<<"m1", "A">>, <<"m2", "A">>}
viG == << <<"A", "M">> >>

\* two writers each lacking the other's fork (D0_stall*): G {a1, x, b, d};
\* writers b and d, granted concurrently (each lacks the other's grant at
\* first: Hidden; G's initial epoch boxes both, GLate {}, and each one's fork
\* leaves the other out), may each fork G once unprompted; a1 removes reader x and learns
\* nothing after (NoSync: gone for good), so its removal epoch is the one way b
\* and d learn of x's departure
sActs == <<"G">>
sMem == {<<"G", "a1">>, <<"G", "x">>, <<"G", "b">>, <<"G", "d">>}
sAdm == {<<"G", "a1">>, <<"G", "b">>, <<"G", "d">>}
sLearners == {"a1", "b", "d"}
sDeps == {<<"x", "G", "a1">>}
sEager == {<<"b", "G">>, <<"d", "G">>}
sG == << <<"G", "b">>, <<"G", "d">> >>
sHide == {<<"b", <<"G", "d">> >>, <<"d", <<"G", "b">> >>}
sNoLate == {}
sNoSync == {<<"a1", "G">>}
\* above A: A holds G's role; a1 (admin of A and G) removes node E from A,
\* the removal alone; a2 (A's other admin) may fork A once
\* unprompted, a1 may rotate G once unprompted
uActs == <<"G", "A">>
uMem == {<<"G", "a1">>, <<"G", "A">>, <<"A", "a1">>, <<"A", "a2">>, <<"A", "E">>}
uAdm == {<<"G", "a1">>, <<"A", "a1">>, <<"A", "a2">>}
uLearners == {"a1", "a2"}
uDeps == {<<"E", "A", "a1">>}
uEager == {<<"a2", "A">>, <<"a1", "G">>}
\* ... with a1 the one admin of A (two admins both rotating A for the removal
\* fork it, and the merge and G's moves after it outrun MaxE 7) and r, a
\* node reading G only through A
u1Mem == (uMem \ {<<"A", "a2">>}) \cup {<<"A", "r">>}
u1Adm == uAdm \ {<<"A", "a2">>}
u1Learners == {"a1", "r"}
u1Eager == {<<"a1", "G">>}
uG == << <<"G", "A">> >>
\* ... and g2, a second admin of G not reading A (it re-seals A where a1's
\* rotation of G left it out)
u2Mem == uMem \cup {<<"G", "g2">>}
u2Adm == uAdm \cup {<<"G", "g2">>}
u2Learners == uLearners \cup {"g2"}
u2NoSync == {<<"g2", "A">>}
\* ... with no rotation of A made without knowing the removal (a2 may not
\* rotate unprompted)
u2Eager == {<<"a1", "G">>}
\* readers above (Walk "mark"): M holds A's role,
\* A holds G's; R, the one admin of G, reads M (so A through M) and may
\* rotate neither; a1 the admin of A, m1 of M; m1 removes E from M
vActs == <<"G", "A", "M">>
vMem == {<<"G", "R">>, <<"G", "A">>, <<"A", "a1">>, <<"A", "M">>,
         <<"M", "m1">>, <<"M", "R">>, <<"M", "E">>}
vAdm == {<<"G", "R">>, <<"A", "a1">>, <<"M", "m1">>}
vLearners == {"R", "a1", "m1"}
vDeps == {<<"E", "M", "m1">>}
vG == << <<"G", "A">>, <<"A", "M">> >>
\* ... and g2, a second admin of G reading neither A nor M (it re-seals A
\* where R left it out)
v2Mem == vMem \cup {<<"G", "g2">>}
v2Adm == vAdm \cup {<<"G", "g2">>}
v2Learners == vLearners \cup {"g2"}
v2NoSync == {<<"g2", "A">>, <<"g2", "M">>}
\* mint admin (spec/keys.md §2 Key access): F (node f1) is
\* T's mint admin, its record grant first in grant order; T is granted on F
\* later, closing a cycle, so keyless; t1 (T's other admin) removes F from T,
\* after which T's grant on F has key access and F's epochs need a re-seal to
\* T. f1 writes T through F until it knows the removal; f1 may rotate F once
\* unprompted
faActs == <<"F", "T">>
faMem == {<<"F", "f1">>, <<"F", "T">>, <<"T", "F">>, <<"T", "t1">>}
faAdm == {<<"F", "f1">>, <<"T", "t1">>}
faLearners == {"f1", "t1"}
faDeps == {<<"F", "T", "t1">>}
faEager == {<<"f1", "F">>}
faVia == {<<"f1", "T">>}
faMint == {<<"T", "F">>}
faG == << <<"T", "F">>, <<"F", "T">> >>
\* ... and T was dependent (derived from F) until t1's grant gave it its own
\* secrets (T's initial epoch); f1 lacks that rotation at first
faDependent == {<<"T", "F">>}
faUnaware == {<<"f1", "T">>}
\* derivation alone: no grant of T on F
fdMem == faMem \ {<<"F", "T">>}
fdG == << <<"T", "F">> >>
\* a holder's admin removed from it (gone): T holds X's role; c, X's
\* one admin, reads T and is removed from it by a1, T's admin (alone or with
\* T's rotation); with lDeps2, d too. c may rotate X once unprompted and
\* writes X. Under Follow c syncs T only while it reads
\* T, and learns T's later keysets only as T's readers log them under X or
\* report them stranded (Notice)
lActs == <<"X", "T">>
lMem == {<<"X", "c">>, <<"X", "T">>, <<"T", "a1">>, <<"T", "c">>, <<"T", "d">>}
lAdm == {<<"X", "c">>, <<"T", "a1">>}
lLearners == {"a1", "c"}
lDeps == {<<"c", "T", "a1">>}
lDeps2 == lDeps \cup {<<"d", "T", "a1">>}
lEager == {<<"c", "X">>}
lG == << <<"X", "T">> >>
lSecret == "secret"
lRole == "role"
lFollow == TRUE
\* a departure from a holder whose secrets the admin never held
\* (Order): as lActs, c not in T; a1
\* removes d (alone or with T's rotation); c learns the removal from T's
\* logged copies, T's keysets as T's readers log them under X or report them
\* stranded
oMem == {<<"X", "c">>, <<"X", "T">>, <<"T", "a1">>, <<"T", "d">>}
oDeps == {<<"d", "T", "a1">>}
\* reader boxing and the relay (issues/waits-on-a-designated-node.md): as
\* oMem with r, a direct reader of X; c (X's one admin and writer) may be
\* gone for good at any point (Absent): T's members read X's current epochs
\* again only through r, which learns T's next keyset from a1's relayed
\* stranded report and re-seals T
yMem == oMem \cup {<<"X", "r">>}
yLearners == {"a1", "c", "r"}
\* a hostile reader's boxes: yMem with no removal; a1 may rotate T once,
\* so X's box to T goes stale and c rotates X once; r, hostile, boxes any
\* party at any keyset it knows at X's current epochs. Under the rule it
\* forces no further rotation of X
hDeps == {}
hEager == {<<"a1", "T">>}
HostileForcesNone == Cardinality({e \in DOMAIN ep : ep[e].act = "X" /\ ep[e].n > 0}) <= 1
\* ... with a1 removing d from T (alone or with T's rotation) and nothing
\* eager: X's box to T at its first keyset blocks X, and c's one rotation
\* boxes T at its knowing keyset or leaves it out (recorded) until T re-keys.
\* r's boxes force at most one more rotation of X per rotation of T
RotsOf(t) == Cardinality({e \in DOMAIN ep : ep[e].act = t /\ ep[e].n > 0})
HostileBounded == RotsOf("X") <= 1 + RotsOf("T")
\* probe (expected to fail): r's box to T at a keyset an epoch of X left T out at
ProbeHostileOut == ~\E r \in rs : r.by \in Hostile /\ r.h = "T" /\ \E e \in DOMAIN ep : <<"T", r.key.k>> \in ep[e].out
\* a destroyed holder (spec/keys.md \S 12 Holders, Destroyed): X {x1, T},
\* T {t1, G, E}, G {g1, d}: x1 is X's one admin and writes X; t1 removes E
\* from T (alone or with T's rotation) and T may be destroyed at any time; d, a reader
\* of X through G and T, lacks T's epochs at first. Once T is destroyed nobody
\* reads X through it: X's box to T is a departure and x1 rotates without it
ndActs == <<"X", "T", "G">>
ndMem == {<<"X", "x1">>, <<"X", "T">>, <<"T", "t1">>, <<"T", "G">>, <<"T", "E">>,
         <<"G", "g1">>, <<"G", "d">>}
ndAdm == {<<"X", "x1">>, <<"T", "t1">>, <<"G", "g1">>}
ndDeps == {<<"E", "T", "t1">>}
ndG == << <<"X", "T">>, <<"T", "G">> >>
ndUnaware == {<<"d", "T">>}
ndDestroyable == {"T"}
ndOff == FALSE
\* smaller: g1 (t2) acts not
ndsLearners == {"x1", "t1", "d"}
nrsLearners == {"x1", "t2", "d"}
\* liveness: no removal, E left out; x1 and d alone act
ndlMem == ndMem \ {<<"T", "E">>}
ndlLearners == {"x1", "d"}
\* recursion: T's holder T2 destroyed too: X {x1, T}, T {t1, T2},
\* T2 {t2, G, E}, G {g1, d}; t2 removes E from T2
nrActs == <<"X", "T", "T2", "G">>
nrMem == {<<"X", "x1">>, <<"X", "T">>, <<"T", "t1">>, <<"T", "T2">>,
         <<"T2", "t2">>, <<"T2", "G">>, <<"T2", "E">>, <<"G", "g1">>, <<"G", "d">>}
nrAdm == {<<"X", "x1">>, <<"T", "t1">>, <<"T2", "t2">>, <<"G", "g1">>}
nrDeps == {<<"E", "T2", "t2">>}
nrG == << <<"X", "T">>, <<"T", "T2">>, <<"T2", "G">> >>
nrUnaware == {<<"d", "T">>, <<"d", "T2">>}
nrDestroyable == {"T", "T2"}
=============================================================================
