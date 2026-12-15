---- MODULE NeverHeld ----
\* Removed is never held (notes/principles.md) over one thing T's secrets ladder
\* (notes/never-held.md): when may node N take T's secrets, and what does it forget on a loss?
\* World: T minted with admin M (its record, entry 1, opens to anyone holding it; its first
\*   epoch 0 derived from M's), a holder H, and N. Entries are T's role commits, each wrapped
\*   under the sync epoch current before it (`w`); a rotation makes epoch `at` = w + 1 and boxes
\*   every holder there (`overlook`: all but N, a rotator that never saw N's grant), a grant
\*   or re-seal boxes its grantee at `at` = w. N reads M (rM: derives epoch 0, opens boxes to M)
\*   and H (rH: opens boxes to H at H's level). A box reaches N by its claim, which also opens
\*   the commit carrying it; a secret of epoch e opens every entry wrapped under e and, with the
\*   entry carrying e's history box opened, every earlier secret. Copies: a write deciding a
\*   holder's grant (a removal, the record grant's lowering) also opens under the epoch of the
\*   commit that gave that grant (its certificate copy, converge/Routes.tla).
\* Serving (who is given T's thing unit as a stub, Cover): a node is given every entry while a
\*   claim of its own is at the head or M or H holds a role now; an older proof (a sync secret
\*   with a claim at that epoch: taken, or with ProveRO any it can compute) is given the entries
\*   wrapped under it (or copied there); besides, "ever":
\*   every entry wherever N, M (read by N) or H (read by N) ever held a grant (main today);
\*   "narrow": the entries up to the write ending M's or H's grant, to their readers;
\*   "now": nothing more.
\* Rule (when N takes; Judge below): "main" today (immediate, keeps the stub; sync kept where
\*   N holds no grant of its own); "third" (immediate, forget whole on a loss to none);
\*   "gate1" (the direction as built: derive and claim only after a complete pass, judged on
\*   what the secrets taken before opened); "two" (option a: sync after one pass, read after a
\*   pass begun holding sync; a claim's sync stored at the first); "fix" (option c: open with
\*   every secret N can compute, for reading only; take what the role over every held entry so
\*   opened gives; All: and only where every held entry opens and every epoch they name is
\*   reached); "fixNoPass" (fix, judged at once); "fixFirst" (fix, and once a pass judged since
\*   N began following T or last forgot it, a role's growth taken at once, JudgeNow); "roster" (option b: a roster key any box or
\*   derivation gives opens every role entry; taken as fix, All off).
\* A pass rule judges at the end of a complete pass that ends with nothing more served (else
\*   it fetches on). Every rule but main forgets T whole on a loss to none (secrets, content
\*   units with their presence rows, held entries); what is served again is held again. A pass
\*   rule judging none keeps only the entries served by what it took and its coverage, and
\*   neither proves with reading-only secrets nor judges again until a new entry arrives (dec).
\* "served" (the roster served by the roster, design study): role entries open to whoever holds
\*   them; a source judges by its roster the holders N acts for (N proves each by the holder's own
\*   key): while one holds a role N is served every entry; none does, and N holds anything of T,
\*   the write ending each of them (its notice); else nothing. Judged at a pass's end over the
\*   held entries, forgetting all on none. Cover is then "served"; controls: "servedNone" (an
\*   ended holder is told nothing), "servedAsk" (its notice goes to N whatever N holds),
\*   "servedKey" (whoever ever had the roster's key is served every entry), rule "servedNow"
\*   (judged at once, not at a pass's end; forgets at once too). "servedEager": secrets taken and
\*   lost at once by the held entries, with no pass (so read offline); only forgetting T waits for
\*   a pass's end.
\* Lag (a pass that ends with nothing more served, as N can tell it): "none", a source serves
\*   by N's proofs as they are now; otherwise by the proofs it took (pv: N's proofs at its last
\*   Settle, an exchange of filters and Hits), and a pass ends once N holds what the sources
\*   serve (heard out): "naive" so alone, "settled" also with its proofs as they are taken (the
\*   end waits for the exchange). A claim of N's own at the head serves at once (not lagged).
\* N joins (starts following T) at any point; Done ends the world once N is overlooked nowhere.
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS Rule, Cover, Copies, All, ProveRO, MaxE, MaxCur, LMax, Steps, Lag

VARIABLES ents, cur, dl, hl, mStand, lo, done, rM, rH,
          on, hd, tk, ro, units, rows, dec,
          passed, s1, pact, pset, pws, paft, pv,
          waiting, wcnt, lat, fol, cyc, post

world == <<ents, cur, dl, hl, mStand, lo, done, rM, rH>>
node == <<on, hd, tk, ro, units, rows, dec>>
pass == <<passed, s1, pact, pset, pws, paft, pv>>
meter == <<waiting, wcnt, lat, fol, cyc>>
vars == <<world, node, pass, meter, post>>

Max2(a, b) == IF a > b THEN a ELSE b
Min2(a, b) == IF a < b THEN a ELSE b
MaxS(S) == CHOOSE x \in S : \A y \in S : y <= x
Idx == 1..Len(ents)
Ep == 0..MaxCur
Secrets == {1, 2} \X Ep
Sync(S) == {s \in S : s[1] = 1}
HasRead(S) == \E s \in S : s[1] = 2
Gives(r, S) == {s \in S : s[1] <= r}
Immediate == Rule \in {"main", "third", "fixNoPass", "servedNow"}
Open == Rule \in {"served", "servedNow", "servedEager"}

\* ---- what a node opens ----
\* me: "N", or "Z" (the twin, holding no box of N's)
Lv(b, me) == CASE b[1] = "N" -> (IF me = "N" THEN b[2] ELSE 0)
               [] b[1] = "M" -> (IF rM THEN 2 ELSE 0)
               [] OTHER      -> (IF rH THEN b[2] ELSE 0)
BoxS(H, me) == UNION {UNION {{<<r, ents[i].at>> : r \in 1..Lv(b, me)} : b \in ents[i].box} : i \in H}
Der(H) == IF rM /\ 1 \in H THEN {<<1, 0>>, <<2, 0>>} ELSE {}
Opn(H, S, me, cl) == {i \in H : Open \/ i = 1 \/ <<1, ents[i].w>> \in S
                         \/ (Copies /\ <<1, ents[i].cw>> \in S)
                         \/ (cl /\ \E b \in ents[i].box : Lv(b, me) >= 1)}
Hist(H, S, me) == S \cup UNION {UNION {IF <<r, ents[i].at>> \in S
                                          THEN {<<r, e>> : e \in 0..(ents[i].at - 1)} ELSE {}
                                       : r \in {1, 2}} : i \in Opn(H, S, me, TRUE)}
RECURSIVE Fix(_, _, _)
Fix(H, S, me) == LET S2 == Hist(H, S, me) IN IF S2 = S THEN S ELSE Fix(H, S2, me)
Clo(H, T, me) == Fix(H, T \cup BoxS(H, me) \cup Der(H), me)
AllReached(H, S) == Opn(H, S, "N", TRUE) = H /\ \A i \in H : <<1, ents[i].at>> \in S

\* ---- roles, judged over a set of entries ----
LastLvE(E, Op, g, r) == LET I == {i \in Op : E[i].k \in {g, r}}
                        IN IF I = {} THEN 0 ELSE IF E[MaxS(I)].k = g THEN E[MaxS(I)].lv ELSE 0
RoleOfE(E, Op) == Max2(LastLvE(E, Op, "grantN", "removeN"),
                   Max2(IF rM /\ 1 \in Op /\ ~\E i \in Op : E[i].k = "lowerM" THEN 2 ELSE 0,
                        IF rH THEN LastLvE(E, Op, "grantH", "removeH") ELSE 0))
RoleOf(Op) == RoleOfE(ents, Op)
RoleAt(n) == RoleOf(1..n)
RoleFull == RoleOf(Idx)

\* ---- serving ----
AtHead == \E i \in Idx : ents[i].at = cur /\ \E b \in ents[i].box : b[1] = "N"
CovNow(head) == head \/ (rM /\ mStand) \/ (rH /\ hl >= 1)
Proofs(H, T, me, p) == {e \in Ep : <<1, e>> \in (IF p THEN Clo(H, T, me) ELSE T) /\ \E i \in H : ents[i].at = e /\ \E b \in ents[i].box : Lv(b, me) >= 1}
Outdated(P) == {i \in Idx : ents[i].w \in P \/ (Copies /\ ents[i].cw \in P)}
LastIdx(k) == LET I == {i \in Idx : ents[i].k = k} IN IF I = {} THEN 0 ELSE MaxS(I)
HEver == LastIdx("grantH") > 0
\* P: the proofs the sources serve by
ServedAs(P, head, dever) ==
  IF CovNow(head) THEN Idx
  ELSE CASE Cover = "ever" -> IF dever \/ rM \/ (rH /\ HEver) THEN Idx ELSE Outdated(P)
         [] Cover = "narrow" -> Outdated(P) \cup (IF rM THEN 1..LastIdx("lowerM") ELSE {})
                                \cup (IF rH /\ HEver THEN 1..LastIdx("removeH") ELSE {})
         [] OTHER -> Outdated(P)
\* Cover "served..": by the sources' roster; holds: the asker holds something of T
Ended(who) == CASE who = "N" -> LET i == LastIdx("removeN") IN IF i > LastIdx("grantN") THEN {i} ELSE {}
                [] who = "M" -> IF rM /\ LastIdx("lowerM") > 0 THEN {LastIdx("lowerM")} ELSE {}
                [] OTHER -> LET i == LastIdx("removeH") IN IF rH /\ i > LastIdx("grantH") THEN {i} ELSE {}
Notices == Ended("N") \cup Ended("M") \cup Ended("H")
EverHeld == rM \/ LastIdx("grantN") > 0 \/ (rH /\ HEver)
ServedBy(holds) ==
  IF dl >= 1 \/ (rM /\ mStand) \/ (rH /\ hl >= 1) THEN Idx
  ELSE CASE Cover = "served" -> IF holds THEN Notices ELSE {}
         [] Cover = "servedAsk" -> Notices
         [] Cover = "servedKey" -> IF holds /\ EverHeld THEN Idx ELSE {}
         [] OTHER -> {}
NProofs(p) == Proofs(hd, tk \cup ro, "N", p)
ServedP(p) == IF on /\ Open THEN ServedBy(hd # {}) ELSE IF on THEN ServedAs(NProofs(p), AtHead, LastIdx("grantN") > 0) ELSE {}
\* undecided, N proves with every secret it can compute; once a pass judged it no role, only
\* with what it took
ProofsNow == NProofs(ProveRO /\ ~dec)
Served == IF Lag = "none" THEN ServedP(ProveRO /\ ~dec)
          ELSE IF on THEN ServedAs(pv, AtHead, LastIdx("grantN") > 0) ELSE {}

\* ---- the twin: joined now, given N's roles now and never more ----
IdealTk == {s \in Secrets : s[1] <= RoleFull /\ s[2] <= cur}
RECURSIVE TwinIt(_, _)
TwinIt(k, H) == IF k = 0 THEN H ELSE TwinIt(k - 1, ServedAs(Proofs(H, IdealTk, "Z", FALSE), dl >= 1, dl >= 1))
TwinHeld == IF Open THEN ServedBy(FALSE) ELSE TwinIt(MaxE, {})
TwinOpens == Opn(TwinHeld, Clo(TwinHeld, IdealTk, "Z"), "Z", TRUE)
NOpens == Opn(hd, Clo(hd, tk \cup ro, "N"), "N", TRUE)

\* ---- judging: [tk, ro, fg (forget whole)] ----

J(r, S, old) == [tk |-> Gives(r, S), ro |-> {}, fg |-> old # {} /\ Gives(r, S) = {}, dn |-> Gives(r, S) = {}]
SN(H, T) == Clo(H, T, "N")
\* H: the entries judged over; dn: judged to hold nothing
Judge(H, ws) ==
  CASE Rule = "main" ->
         LET S == SN(H, tk) r == RoleOf(Opn(H, S, "N", TRUE)) IN
         [tk |-> Gives(r, S) \cup (IF LastIdx("grantN") > 0 /\ \E i \in H : ents[i].k = "grantN"
                                    THEN {} ELSE Sync(tk)), ro |-> {}, fg |-> FALSE, dn |-> FALSE]
    [] Rule = "third" ->
         LET S == SN(H, tk) IN J(RoleOf(Opn(H, S, "N", TRUE)), S, tk)
    [] Rule = "gate1" ->
         LET S == SN(H, tk) IN J(RoleOf(Opn(H, tk, "N", FALSE)), S, tk)
    [] Rule = "two" ->
         LET S == SN(H, tk \cup ro) IN
         IF ~ws THEN [tk |-> tk, ro |-> Sync(S) \ Der(H), fg |-> FALSE, dn |-> FALSE]
         ELSE J(RoleOf(Opn(H, S, "N", TRUE)), S, tk \cup ro)
    [] Rule = "roster" ->
         LET S == SN(H, tk)
             roster == BoxS(H, "N") # {} \/ Der(H) # {}
         IN J(RoleOf(IF roster THEN H ELSE Opn(H, S, "N", TRUE)), S, tk)
    [] Open -> J(RoleOf(H), SN(H, tk), H)
    [] OTHER ->  \* fix, fixNoPass
         LET S == SN(H, tk) IN
         J(IF ~All \/ AllReached(H, S) THEN RoleOf(Opn(H, S, "N", TRUE)) ELSE 0, S, tk)

\* trim: at a complete pass's end, judged to hold nothing, N keeps only the entries served by
\* what it took and its coverage; with Lag, once its sources took its proofs so (Trim).
Apply(j, wc, trim) ==
  IF j.fg
  THEN /\ hd' = {} /\ tk' = {} /\ ro' = {} /\ units' = FALSE /\ rows' = FALSE
       /\ passed' = FALSE /\ s1' = FALSE /\ pact' = FALSE /\ dec' = FALSE
       /\ fol' = Len(ents)
       /\ cyc' = IF done THEN Min2(cyc + 1, 2) ELSE cyc
       /\ UNCHANGED <<waiting, lat>>
  ELSE /\ tk' = j.tk /\ ro' = j.ro /\ units' = HasRead(j.tk)
       /\ rows' = IF Rule = "main" THEN rows \/ HasRead(j.tk) ELSE HasRead(j.tk)
       /\ IF waiting /\ HasRead(j.tk)
          THEN lat' = Max2(lat, wc) /\ waiting' = FALSE
          ELSE UNCHANGED <<lat, waiting>>
       /\ hd' = IF trim /\ j.dn /\ Lag = "none" THEN hd \cap ServedP(FALSE) ELSE hd
       /\ dec' = (trim /\ j.dn)
       /\ UNCHANGED <<fol, cyc>>

\* ---- the world ----
Holders(ex) == (IF dl >= 1 /\ "N" \notin ex THEN {<<"N", dl>>} ELSE {})
               \cup (IF hl >= 1 /\ "H" \notin ex THEN {<<"H", hl>>} ELSE {})
               \cup (IF mStand /\ "M" \notin ex THEN {<<"M", 2>>} ELSE {})
LastAt(k) == IF LastIdx(k) = 0 THEN 0 ELSE ents[LastIdx(k)].at
Rot(k, ex, cw) == [k |-> k, lv |-> 0, w |-> cur, at |-> cur + 1, cw |-> cw, box |-> Holders(ex)]
Grant(k, l, who) == [k |-> k, lv |-> l, w |-> cur, at |-> cur, cw |-> cur,
                     box |-> {<<who, l>>} \cup (IF mStand THEN {<<"M", 2>>} ELSE {})]

Write(e) ==
  /\ ents' = Append(ents, e)
  /\ LET up == RoleOfE(ents', DOMAIN ents') >= 2 /\ ~HasRead(tk) IN
     /\ waiting' = up
     /\ wcnt' = 0
  /\ paft' = FALSE  \* a pass begun before this write does not count
  /\ UNCHANGED <<done, rM, rH, node, passed, s1, pact, pset, pws, pv, lat, fol, cyc>>

Room == ~done /\ Len(ents) < MaxE
CanRot == Room /\ cur < MaxCur
GrantN(l) == Room /\ l > dl /\ Write(Grant("grantN", l, "N"))
             /\ dl' = l /\ lo' = FALSE /\ UNCHANGED <<cur, hl, mStand>>
RemoveN == CanRot /\ dl >= 1 /\ Write(Rot("removeN", {"N"}, LastAt("grantN")))
           /\ dl' = 0 /\ lo' = FALSE /\ cur' = cur + 1 /\ UNCHANGED <<hl, mStand>>
GrantH(l) == Room /\ l > hl /\ Write(Grant("grantH", l, "H"))
             /\ hl' = l /\ UNCHANGED <<cur, dl, lo, mStand>>
RemoveH == CanRot /\ hl >= 1 /\ Write(Rot("removeH", {"H"}, LastAt("grantH")))
           /\ hl' = 0 /\ lo' = FALSE /\ cur' = cur + 1 /\ UNCHANGED <<dl, mStand>>
LowerM == CanRot /\ mStand /\ Write(Rot("lowerM", {"M"}, 0))
          /\ mStand' = FALSE /\ lo' = FALSE /\ cur' = cur + 1 /\ UNCHANGED <<dl, hl>>
Overlook == CanRot /\ dl >= 1 /\ ~lo /\ Write(Rot("overlook", {"N"}, cur))
            /\ lo' = TRUE /\ cur' = cur + 1 /\ UNCHANGED <<dl, hl, mStand>>
Reseal == Room /\ lo /\ dl >= 1
          /\ Write([k |-> "reseal", lv |-> 0, w |-> cur, at |-> cur, cw |-> cur, box |-> {<<"N", dl>>}])
          /\ lo' = FALSE /\ UNCHANGED <<cur, dl, hl, mStand>>
Done == ~done /\ on /\ ~(dl >= 1 /\ lo) /\ done' = TRUE
        /\ UNCHANGED <<ents, cur, dl, hl, mStand, lo, rM, rH, node, pass, meter>>
Env == \/ \E l \in {1, 2} : GrantN(l) \/ GrantH(l)
       \/ RemoveN \/ RemoveH \/ LowerM \/ Overlook \/ Reseal \/ Done

\* ---- N ----
Join == ~on /\ on' = TRUE /\ fol' = Len(ents)
        /\ UNCHANGED <<world, hd, tk, ro, units, rows, dec, pass, waiting, wcnt, lat, cyc>>
Serve == on /\ \E i \in Served \ hd : hd' = hd \cup {i}
         /\ dec' = FALSE  \* a new entry is judged afresh
         /\ UNCHANGED <<world, on, tk, ro, units, rows, pass, meter>>
\* after Done, N fetches what it is served before it begins or ends a pass (a fair schedule)
First == done => Served \subseteq hd /\ (Lag # "none" => pv = ProofsNow /\ ~(dec /\ ~(hd \subseteq ServedP(FALSE))))
\* N's sources take its proofs as they are now (an exchange: filter, test, Hit)
Settle == on /\ Lag # "none" /\ pv # ProofsNow /\ pv' = ProofsNow
          /\ UNCHANGED <<world, node, passed, s1, pact, pset, pws, paft, meter>>
PassBegin == on /\ First /\ ~pact /\ pact' = TRUE /\ pset' = Served
             /\ pws' = s1 /\ paft' = waiting
             /\ UNCHANGED <<world, node, passed, s1, pv, meter>>
\* servedEager: the secrets the role over the held entries gives now
EagerTk == Gives(RoleOf(hd), SN(hd, tk))
EagerNow == /\ on /\ Rule = "servedEager" /\ EagerTk # tk
            /\ Apply([tk |-> EagerTk, ro |-> {}, fg |-> FALSE, dn |-> FALSE], wcnt, FALSE)
            /\ UNCHANGED <<world, on, passed, s1, pact, pset, pws, paft, pv, wcnt>>
PassEnd == on /\ (Rule = "servedEager" => EagerTk = tk) /\ First /\ pact /\ pset \subseteq hd /\ (Lag = "settled" => pv = ProofsNow)
           /\ LET wc == IF waiting /\ paft /\ ~lo THEN Min2(wcnt + 1, 3) ELSE wcnt IN
              /\ wcnt' = wc
              \* a pass ending with more to fetch (its own entries gave N a new proof) judges nothing
              \* once judged none (dec), nothing is judged again until a new entry arrives
              /\ IF Immediate \/ ~(Served \subseteq hd) \/ dec
                 THEN /\ pact' = FALSE /\ passed' = (passed \/ Immediate) /\ s1' = (s1 \/ Immediate)
                      /\ UNCHANGED <<hd, tk, ro, units, rows, dec, waiting, lat, fol, cyc>>
                 ELSE LET j == Judge(hd, pws) IN
                      /\ Apply(j, wc, Rule # "main")
                      /\ IF j.fg THEN TRUE ELSE pact' = FALSE /\ passed' = TRUE /\ s1' = TRUE
           /\ UNCHANGED <<world, on, pset, pws, paft, pv>>
\* a pass whose source stops serving an entry it began with never completes
PassLost == on /\ pact /\ ~(pset \subseteq hd) /\ ~(pset \subseteq Served) /\ pact' = FALSE
            /\ UNCHANGED <<world, node, passed, s1, pset, pws, paft, pv, meter>>
\* fixFirst: once a pass judged since N began following T (or last forgot it), what the role over
\* the held entries gives more is taken at once; a loss still waits for a pass's end
JudgeNow == on /\ First /\ (Immediate \/ (Rule = "fixFirst" /\ passed /\ ~dec))
            /\ LET j == Judge(hd, TRUE) IN
               /\ (j.fg \/ j.tk # tk \/ j.ro # ro)
               /\ (Rule = "fixFirst" => ~j.fg /\ ~j.dn /\ tk \subseteq j.tk)
               /\ Apply(j, wcnt, FALSE)
               /\ IF j.fg THEN TRUE ELSE UNCHANGED <<pact, passed, s1>>
            /\ UNCHANGED <<world, on, pset, pws, paft, pv, wcnt>>
\* judged none, N drops what it is no longer served once its sources took its proofs without
\* the reading-only ones (else they serve the entries again, each a new entry: a loop)
Trim == on /\ Lag # "none" /\ dec /\ pv = ProofsNow /\ ~(hd \subseteq ServedP(FALSE))
        /\ hd' = hd \cap ServedP(FALSE)
        /\ UNCHANGED <<world, on, tk, ro, units, rows, dec, pass, meter>>
Node == Join \/ Serve \/ Settle \/ Trim \/ PassBegin \/ PassEnd \/ PassLost \/ JudgeNow \/ EagerNow

Init == /\ ents = <<[k |-> "mint", lv |-> 0, w |-> 0, at |-> 0, cw |-> 0, box |-> {}]>>
        /\ cur = 0 /\ dl = 0 /\ hl = 0 /\ mStand = TRUE /\ lo = FALSE /\ done = FALSE
        /\ rM \in BOOLEAN /\ rH \in BOOLEAN
        /\ on = FALSE /\ dec = FALSE /\ hd = {} /\ tk = {} /\ ro = {} /\ units = FALSE /\ rows = FALSE
        /\ passed = FALSE /\ s1 = FALSE /\ pact = FALSE /\ pset = {}
        /\ pws = FALSE /\ paft = FALSE /\ pv = {}
        /\ waiting = rM /\ wcnt = 0 /\ lat = 0 /\ fol = 0 /\ cyc = 0 /\ post = 0

\* post: N's steps since Done, up to Steps
Next == \/ Env /\ UNCHANGED post
        \/ Node /\ post' = IF done THEN Min2(post + 1, Steps) ELSE post
Spec == Init /\ [][Next]_vars

\* ---- properties ----
\* Quiet: after quiet, nothing to serve, a pass ended, and judging changes nothing.
Settled == /\ done /\ on /\ Served \subseteq hd /\ (Immediate \/ passed)
           /\ (Lag # "none" => pv = ProofsNow)
           /\ IF ~Immediate /\ dec THEN tk = {} /\ ro = {} /\ hd \subseteq ServedP(FALSE)
              ELSE LET j == Judge(hd, s1) IN
                   /\ ~j.fg /\ j.tk = tk /\ j.ro = ro
                   /\ (Immediate \/ ~j.dn)
\* NeverHeld (after quiet N holds what the twin does): secrets, content units and their
\* presence rows (QSecrets; with Live: a node granted reads), T's entries (QHeld), what it opens
\* (QOpens).
QSecrets == Settled => tk \cup ro = IdealTk /\ units = (RoleFull >= 2) /\ rows = units
QHeld == Settled => hd = TwinHeld
QOpens == Settled => NOpens = TwinOpens
\* No loop: after Done, N forgets T whole at most once.
NoLoop == cyc <= 1
\* Bound: N reads only on a role that stood at some point since it last began following T
\* (never on one its sources had ended before it joined or forgot T).
Bound == HasRead(tk) => \E n \in fol..Len(ents) : n >= 1 /\ RoleAt(n) >= 2
\* Latency: passes begun after the last write while N's role gives read, ended while N is left
\* out nowhere, before N reads.
Latency == lat <= LMax /\ (waiting => wcnt <= LMax)
\* Old (in place of Bound where N reads at once): every read secret N holds is of an epoch no later
\* than one at which some role of N stood.
Old == \A s \in tk : s[1] = 2 => \E n \in Idx : RoleAt(n) >= 2 /\ s[2] <= ents[n].at
\* NoLater: N holds no role write made after its last role here ended (the ending write aside).
NoLater == \A i \in hd : \E n \in Max2(i - 1, 1)..Len(ents) : RoleAt(n) >= 1
\* Live: Steps node steps after Done (fetching first), N has settled; a loop never does.
Live == Steps > 0 /\ post >= Steps => Settled
====
