---- MODULE NetStream ----
(* The data half of the sync spec (spec/sync-streams.md): a node-wide log, opaque cursors,
   one Pull per side of a connection, joins, restarts, record loss, deletion-event expiry,
   restored or copied stores, and `Synced`. Node "a" talks to one peer node: "b", or "c", a copy
   of b's store taken at some instant. A rule of the design is a flag; turning it off must break
   a property. The shared set is NetShared.tla: here who may open is the ghost `roles`, a
   server's open of a unit (`srv`) is its statement (spec/sync-opens.md §3 Statements), kept
   until acknowledged and stated first on a connection taking the record, and a requester's
   naming is implicit (it names every unit; with ReqStmt it is stated too, and an answer page is
   its answerer's statement). A record has a position (§3 Record position): a
   connection whose side names the peer a position not of the peer's record is a first contact.
   A member that stops being shared keeps the requester's own position while the connection
   lasts (§6 Positions). With Trim, a cursor or join position below the deletion horizon (the newest
   expired deletion event) is answered from the start, marked trimmed. With TrackPres, a node keeps
   the presence of entries at its peer (what the peer's stream showed present and not removed
   since); a listing from the start, when it completes, replaces the presence of its members
   (PresReplace "whole": every such listing; "trimmed": only a trimmed one). *)
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS
    Entries, Ls, EL, Author,        \* entries, units, an entry's unit, its writer
    PageK,                          \* events per reply page
    Stores, Dials,                  \* {"a","b"} or {"a","b","c"}; <<dialer, listener>> pairs allowed
    MaxRestart, MaxRecLoss, MaxDelete, MaxExpire, MaxClone, MaxDrop, MaxRemove,
    Retire,                         \* the copy replaces b (a restore) or runs beside it
    IncCheck,                       \* a cursor is honoured only on this store's own history
    KeepHistory,                    \* the first append after a start records the incarnation before it, so a restart honours earlier cursors
    ListingDels,                    \* a from-the-start reply carries the deletion events the log still holds
    Infer,                          \* "literal" (issue) | "knew" (spec/sync-judgement.md §3) | "none" (proposed)
    JoinDurable,                    \* an unfinished join keeps its own position until its last page
    CursorOnApply,                  \* the stored cursor advances only with the applied reply
    ServerGate,                     \* each reply is judged on the server's S now
    BothPull,                       \* the listener pulls too
    StmtKept,                       \* a statement is kept until acknowledged and stated again on the next connection
    ReqStmt,                        \* the requester's naming is stated too, and an answer page is its answerer's
                                    \* statement, in flight until read (lost with a drop): a server shares l only
                                    \* once it holds the requester's statement naming l
    Rejoin,                         \* spec/sync-streams.md §4 Joining: a join refused while l is still a member
                                    \* at the requester is named again, once per connection (else the requester
                                    \* leaves it unjoined)
    RecPos,                         \* a record older than its peer was told counts as lost (a first contact)
    LeftVoid,                       \* spec/sync-opens.md §6 Incarnations: a reply from the start drops the position
                                    \* and presence a member that left the stream keeps
    WholeNaming,                    \* a stand-in for spec/sync-opens.md §3 Statements (README): a side whose peer's record position
                                    \* at Resume is past the latest the peer gave it states its whole naming first
    Rearm,                          \* a change announced during a Pull denies that Pull's caught-up
    Trim,                           \* a position below the deletion horizon is answered from the start (trimmed)
    TrackPres,                      \* model presence at the peer
    PresReplace,                    \* "whole" | "trimmed": which completed listings replace presence
    ServeHalf,                      \* caught up's serving half: "apply" (the peer pulled to the end and
                                    \* Applied it), "serve" (served to the end, Applied not awaited), "none"
    Echo                            \* how a server learns what its requester holds (spec/sync-judgement.md §4
                                    \* `known`): "stream" (only the requester's own stream shows it: a requester
                                    \* streams back what it took), "applied" (also each Added it sent that the
                                    \* requester reported applied and did not tell refused; a server lists no
                                    \* Added its requester counts it holding, outside a listing from the start;
                                    \* the Applied carries the requester's log end, the anchor, which the next
                                    \* Pull to that requester names: a server answers from the start when its
                                    \* history lacks it; the held anchor is replaced only once a reply on the
                                    \* connection checked it, a newer one and the counts it carries waiting
                                    \* till then, both ending with the connection: a count stands only on an
                                    \* anchor checked on the connection that counts it),
                                    \* "untold" (control: an applied send counts though the requester holds it
                                    \* not), "uncounted" (control: the filter without counting applied sends),
                                    \* "durable" (control: what the peer counts kept across connections),
                                    \* "unanchored" (control: no anchor), "unchecked" (control: every Applied
                                    \* replaces the held anchor at once), "carried" (control: a waiting anchor's
                                    \* counts taken at once, the anchor kept across connections and promoted by
                                    \* a later connection's check of the held one), "window" (control: a
                                    \* listing from the start reports only its last page, and the server counts
                                    \* that page's sends alone, its window passed, while the requester counts
                                    \* every page's)

A == "a"
Other(x, l) == CHOOSE y \in l : y # x
Inf == 99
NoCur == [lid |-> 0, inc |-> 0, pos |-> 0]

NoPos == [inc |-> 0, cnt |-> 0]
Mem0 == [st |-> "out", c |-> NoCur]
Rec0 == [rid |-> 0, cur |-> NoCur, mem |-> [l \in Ls |-> Mem0], srv |-> [l \in Ls |-> FALSE],
         ack |-> [l \in Ls |-> FALSE], psrv |-> [l \in Ls |-> FALSE],
         rpos |-> NoPos, rends |-> {}, rdrawn |-> FALSE, ppos |-> NoPos,
         listing |-> [on |-> FALSE, seen |-> {}], knew |-> {}, everCur |-> FALSE,
         pres |-> {}, plist |-> [l \in Ls |-> "none"], anc |-> NoCur, anew |-> NoCur, ancOk |-> FALSE, apend |-> {}, rep |-> {}, rj |-> {}]
\* srv: this side's open of each unit toward the peer (its naming); ack: the one the peer
\* acknowledged; psrv: the peer's latest statement held. rpos: the record position (incarnation,
\* count), rends the incarnations before it with the count each ended at, rdrawn whether this
\* start drew one; ppos: the latest position the peer gave.
\* anc: the anchor, a position of the peer's log covering every send of this node it counts the peer
\* holding; anew: a newer one waiting for a reply on the connection to check anc, apend the counts
\* it carries; ancOk: one has. rep (control "window"): what a listing's pages took, unreported.
\* rj: the members whose refused join was named again on the connection up.
Store0(seed, inc) == [log |-> {}, end |-> 0, held |-> {}, tomb |-> {}, lid |-> seed, inc |-> inc, seed |-> seed, draws |-> 0,
                     pend |-> FALSE, hist |-> {[inc |-> inc, end |-> Inf]}, rec |-> Rec0, hz |-> 0, rdraws |-> 0]
NoReply == [on |-> FALSE, items |-> {}, whole |-> FALSE, listing |-> FALSE, more |-> FALSE, cur |-> NoCur, refused |-> {}, stale |-> FALSE, asked |-> {}, before |-> {},
            lfrom |-> {}, ltrim |-> {}, snap |-> {}, acks |-> [took |-> {}, gone |-> {}, anc |-> NoCur]]

VARIABLES st, link, dialer, inflight, active, cloned, cu, dirty, ever, written,
          roles, cnt, unforced, lostW, badServe, ctd, ans
\* ctd[s]: what s's peer on the connection up counts s holding from the sends s reported applied
\* (Echo # "stream"): an entry with the position of s's event of it then. Kept with the connection:
\* an Applied lost with it is no count, and the cursor its peer stored covers what it skipped.
\* ans[s] (ReqStmt): s's answers in flight to its peer, each to the peer's statement of l (`open`) and
\* stating s's own naming of l (`nm`), with s's record position after the write (`pos`).
vars == <<st, link, dialer, inflight, active, cloned, cu, dirty, ever, written, roles, cnt, unforced, lostW, badServe, ctd, ans>>

Init ==
    /\ st = [s \in Stores |-> IF s = "a" THEN Store0(1, 1) ELSE Store0(2, 2)]
    /\ link = {}
    /\ dialer = A
    /\ inflight = [s \in Stores |-> NoReply]
    /\ active = {A, "b"}
    /\ cloned = FALSE
    /\ cu = [s \in Stores |-> [l \in Ls |-> FALSE]]
    /\ dirty = [s \in Stores |-> FALSE]
    /\ ever = {}
    /\ written = {}
    /\ roles = [s \in Stores |-> [l \in Ls |-> TRUE]]
    /\ cnt = [restart |-> 0, recloss |-> 0, delete |-> 0, expire |-> 0, clone |-> 0, drop |-> 0, remove |-> 0, rid |-> 0]
    /\ unforced = FALSE
    /\ lostW = {}
    /\ badServe = FALSE
    /\ ctd = [s \in Stores |-> {}]
    /\ ans = [s \in Stores |-> {}]

\* Logging ------------------------------------------------------------------
Drop_e(lg, e) == {ev \in lg : ev.e # e}
\* The first append after a start draws the new incarnation and ends the one before.
Drawn(s) ==
    IF ~s.pend THEN s
    ELSE LET i == 10 * s.seed + s.draws + 1 IN
         [s EXCEPT !.inc = i, !.draws = @ + 1, !.pend = FALSE,
                   !.hist = IF KeepHistory
                            THEN {IF h.inc = s.inc THEN [inc |-> h.inc, end |-> s.end] ELSE h : h \in @}
                                 \cup {[inc |-> i, end |-> Inf]}
                            ELSE {[inc |-> i, end |-> Inf]}]
LogAdd(s0, e) ==
    IF e \in s0.held \/ e \in s0.tomb THEN s0
    ELSE LET s == Drawn(s0) IN
         [s EXCEPT !.log = Drop_e(@, e) \cup {[pos |-> s.end + 1, k |-> "add", e |-> e]},
                   !.end = @ + 1, !.held = @ \cup {e}]
LogDel(s0, e) ==
    IF e \in s0.held
    THEN LET s == Drawn(s0) IN
         [s EXCEPT !.log = Drop_e(@, e) \cup {[pos |-> s.end + 1, k |-> "del", e |-> e]},
                   !.end = @ + 1, !.held = @ \ {e}, !.tomb = @ \cup {e}]
    ELSE [s0 EXCEPT !.tomb = @ \cup {e}]
RECURSIVE Fold(_, _)
Fold(s, its) ==
    IF its = {} THEN s
    ELSE LET i == CHOOSE x \in its : TRUE
         IN Fold(IF i.k = "add" THEN LogAdd(s, i.e) ELSE LogDel(s, i.e), its \ {i})

\* Serving ------------------------------------------------------------------
Dels(s) == {ev \in s.log : ev.k = "del"}
MinPos(S) == CHOOSE p \in {ev.pos : ev \in S} : \A ev \in S : p <= ev.pos
Lineage(c, s) == \E h \in s.hist : h.inc = c.inc /\ c.pos <= h.end
Valid(c, s) ==
    /\ c # NoCur /\ c.lid = s.lid /\ c.pos <= s.end
    /\ (IncCheck => Lineage(c, s))
    /\ (Trim => c.pos >= s.hz)
Trimmed(c, s) == Trim /\ c # NoCur /\ c.pos < s.hz
Anchored == Echo \notin {"stream", "unanchored"}
\* The anchor names a position of this history (deletion expiry does not matter to it).
AncBad(r, s) == Anchored /\ r.anc # NoCur /\ ~(r.anc.lid = s.lid /\ r.anc.pos <= s.end /\ Lineage(r.anc, s))
\* Real need for a from-the-start reply: nothing to resume from, or a restored
\* or copied store's other history.
Forced(r, s) ==
    \/ r.cur = NoCur /\ ~r.everCur
    \/ r.cur # NoCur /\ (r.cur.lid # s.lid \/ (cloned /\ (r.cur.pos > s.end \/ ~Lineage(r.cur, s))))
    \/ Trimmed(r.cur, s)
    \/ cloned /\ AncBad(r, s)

\* y's statements toward its peer not told (acknowledged) yet. y states each before it reads the
\* peer's next message (spec/sync-opens.md §3 Statements), so those untold when it reads a Pull reach
\* the requester before the reply (`before`: each unit and the open stated), those made later after it.
Untold(y) == {l \in Ls : st[y].rec.srv[l] # st[y].rec.ack[l]}
Told(y) == Untold(y) = {}

\* The first write of the peer's statements since a start draws a new incarnation of the record
\* position, the one before kept with the count it ended at.
RecWrite(s) ==
    LET s1 == IF s.rec.rdrawn THEN s
              ELSE [s EXCEPT !.rdraws = @ + 1, !.rec.rdrawn = TRUE,
                             !.rec.rends = IF s.rec.rpos = NoPos THEN @ ELSE @ \cup {s.rec.rpos},
                             !.rec.rpos = [inc |-> 100 + 10 * s.seed + s.rdraws + 1, cnt |-> s.rec.rpos.cnt]]
    IN [s1 EXCEPT !.rec.rpos.cnt = @ + 1]
\* A position named at Resume is of the record (§3 Record position); none named passes.
OfRec(p, r) == p = NoPos \/ \E q \in r.rends \cup {r.rpos} : q.inc = p.inc /\ p.cnt <= q.cnt
\* Where member l stands at x: the stream's cursor, a join's own position; none while a listing
\* from the start is under way (it stores no cursor until read to its end).
OwnPos(r, l) == IF r.listing.on THEN NoCur ELSE IF r.mem[l].st = "stream" THEN r.cur ELSE r.mem[l].c

Page(S) == {ev \in S : Cardinality({u \in S : u.pos < ev.pos}) < PageK}

Pull(x) ==
    LET y == Other(x, link)
        r == st[x].rec
        s == st[y]
        cv == Valid(r.cur, s)
        wholeNew == ~cv \/ AncBad(r, s)
        From(l) ==
            IF wholeNew THEN 0
            ELSE IF r.mem[l].st = "join"
                 THEN IF Valid(r.mem[l].c, s) THEN r.mem[l].c.pos ELSE 0
                 ELSE r.cur.pos
        Shares(l) == s.rec.srv[l] /\ (ReqStmt => s.rec.psrv[l])
        Shared(l) == r.mem[l].st \in {"join", "stream"} /\ (Shares(l) \/ ~ServerGate)
        Carried(ev) == ev.k = "add" \/ ListingDels \/ ~(wholeNew \/ r.mem[EL[ev.e]].st = "join")
        FromStart(l) == wholeNew \/ (r.mem[l].st = "join" /\ From(l) = 0)
        \* the requester counts the server holding e as of the server's event at or after this one
        Counted(ev) == Echo # "stream" /\ ev.k = "add" /\ ~FromStart(EL[ev.e])
                       /\ \E c \in ctd[y] : c.e = ev.e /\ c.pos >= ev.pos
        all == {ev \in s.log : Shared(EL[ev.e]) /\ ev.pos > From(EL[ev.e]) /\ Carried(ev) /\ ~Counted(ev)}
        pg == Page(all)
        more == pg # all
        p == IF more THEN CHOOSE q \in {ev.pos : ev \in pg} : \A ev \in pg : ev.pos <= q ELSE s.end
        refused == {l \in Ls : ~Shares(l) /\ r.mem[l].st = "join"}
        lfrom == IF wholeNew THEN {l \in Ls : r.mem[l].st # "out"}
                 ELSE {l \in Ls : r.mem[l].st = "join" /\ ~Valid(r.mem[l].c, s)}
        ltrim == IF wholeNew THEN (IF Trimmed(r.cur, s) THEN lfrom ELSE {})
                 ELSE {l \in lfrom : Trimmed(r.mem[l].c, s)}
    IN
    /\ x \in link
    /\ ~inflight[x].on
    /\ x = dialer \/ BothPull
    \* x's statements and answers reach y before its Pull (a join goes after the statement it rests on)
    /\ ans[x] = {}
    /\ ReqStmt => \A l \in Untold(x) : \E a \in ans[y] : a.l = l
    /\ \E l \in Ls : r.mem[l].st \in {"join", "stream"} /\ ~cu[x][l]
    /\ inflight' = [inflight EXCEPT ![x] =
            [on |-> TRUE, items |-> {[k |-> ev.k, e |-> ev.e] : ev \in pg},
             whole |-> wholeNew, listing |-> wholeNew \/ r.listing.on, more |-> more,
             cur |-> [lid |-> s.lid, inc |-> s.inc, pos |-> p], refused |-> refused, stale |-> FALSE, asked |-> {l \in Ls : r.mem[l].st \in {"join", "stream"}},
             before |-> {<<l, st[y].rec.srv[l]>> : l \in Untold(y)},
             lfrom |-> IF TrackPres THEN lfrom ELSE {}, ltrim |-> IF TrackPres THEN ltrim ELSE {},
             snap |-> IF TrackPres THEN {e \in s.held : Shared(EL[e])} ELSE {},
             acks |-> [took |-> {}, gone |-> {}, anc |-> NoCur]]]
    /\ st' = [st EXCEPT ![x].rec.cur = IF CursorOnApply THEN @ ELSE inflight'[x].cur,
                        ![x].rec.everCur = IF CursorOnApply THEN @ ELSE TRUE]
    /\ unforced' = (unforced \/ (wholeNew /\ ~r.listing.on /\ ~Forced(r, s)))
    /\ badServe' = (badServe \/ \E ev \in pg : ~roles[x][EL[ev.e]])
    /\ UNCHANGED <<link, dialer, active, cloned, cu, dirty, ever, written, roles, cnt, lostW, ctd, ans>>

Apply(x) ==
    LET y == Other(x, link)
        rp == inflight[x]
        r == st[x].rec
        s1 == Fold(st[x], rp.items)
        listing2 == IF rp.whole THEN [on |-> TRUE, seen |-> {i.e : i \in rp.items}]
                    ELSE IF r.listing.on THEN [r.listing EXCEPT !.seen = @ \cup {i.e : i \in rp.items}]
                    ELSE r.listing
        lastPage == rp.listing /\ ~rp.more
        Member(e) == r.mem[EL[e]].st # "out"
        candidates ==
            IF Infer = "none" \/ ~lastPage THEN {}
            ELSE IF Infer = "literal"
                 THEN {e \in s1.held : Member(e) /\ e \notin listing2.seen}
                 ELSE {e \in s1.held : Member(e) /\ e \notin listing2.seen /\ e \in r.knew}
        s2 == Fold(s1, {[k |-> "del", e |-> e] : e \in candidates})
        Mem2(l) ==
            LET m == r.mem[l] IN
            IF l \in rp.refused /\ m.st = "join" /\ ~(Rejoin /\ l \notin r.rj) THEN [st |-> "idle", c |-> m.c]
            ELSE IF l \in rp.refused \/ m.st \in {"out", "idle"} \/ l \notin rp.asked THEN m
            ELSE IF m.st = "join" /\ rp.more /\ JoinDurable /\ ~rp.whole THEN [st |-> "join", c |-> rp.cur]
            ELSE [st |-> "stream", c |-> NoCur]
        mem2 == [l \in Ls |-> Mem2(l)]
        \* presence: events mark it; a completed listing from the start replaces its members' (the
        \* server's holdings when it read the last page: what the listing showed, horizon checked)
        pres1 == (r.pres \cup {i.e : i \in {i \in rp.items : i.k = "add"}}) \ {i.e : i \in {i \in rp.items : i.k = "del"}}
        plist1 == [l \in Ls |-> IF l \in rp.lfrom THEN (IF l \in rp.ltrim THEN "trim" ELSE "whole") ELSE r.plist[l]]
        Done(l) == plist1[l] # "none" /\ ~rp.more /\ mem2[l].st = "stream" /\ l \in rp.asked
        Repl(l) == Done(l) /\ (PresReplace = "whole" \/ plist1[l] = "trim")
        pres2 == {e \in pres1 : ~Repl(EL[e])} \cup {e \in rp.snap : Repl(EL[e])}
        \* this reply checked x's held anchor: the counts waiting with a newer one stand, but what
        \* the reply shows since (a deletion, a completed listing's holdings) overrides them
        pend == {e \in r.apend \ {i.e : i \in {i \in rp.items : i.k = "del"}} : ~Repl(EL[e])}
        plist2 == [l \in Ls |-> IF Done(l) \/ mem2[l].st = "out" THEN "none" ELSE plist1[l]]
        \* the server's sends this Applied reports: each Added the requester holds now counts, each
        \* it does not is told (before the Applied) and counts it absent
        sent == {i.e : i \in {i \in rp.items : i.k = "add"}}
        took == sent \cap s2.held
        EvPos(e) == (CHOOSE ev \in s2.log : ev.e = e).pos
        anc == IF Anchored /\ took # {} THEN [lid |-> s2.lid, inc |-> s2.inc, pos |-> s2.end] ELSE NoCur
        \* control "window": a page of a listing from the start with more to come reports nothing
        midList == Echo = "window" /\ rp.listing /\ rp.more
        tookAt == {[e |-> e, pos |-> EvPos(e)] : e \in took}
        ack == CASE Echo \in {"applied", "durable", "unanchored", "unchecked", "carried"} -> [took |-> took, gone |-> sent \ took, anc |-> anc]
                 [] Echo = "window" -> [took |-> IF midList THEN {} ELSE took, gone |-> sent \ took, anc |-> IF midList THEN NoCur ELSE anc]
                 [] Echo = "untold" -> [took |-> sent, gone |-> {}, anc |-> anc]
                 [] OTHER -> [took |-> {}, gone |-> {}, anc |-> NoCur]
        \* the Applied reaches y after y's reply in flight from x (sent before it), else at once
        queued == inflight[y].on
        Acked(p, a) == (p \cup a.took) \ a.gone
        \* this reply checked x's held anchor: a newer one replaces it, else a listing from the start
        \* spends it (its end replaces presence); then the Applied that waited for it (y's)
        anc1 == IF r.anew # NoCur THEN r.anew ELSE IF rp.whole THEN NoCur ELSE r.anc
        anc2 == IF rp.acks.anc # NoCur THEN rp.acks.anc ELSE anc1
        \* y's anchor from this Applied: replaces y's once a reply checked it, else waits
        yr == st[y].rec
        yNow == ack.anc # NoCur /\ (yr.ancOk \/ yr.anc = NoCur \/ Echo = "unchecked")
        \* its counts wait with it (the control "carried": counted at once)
        yWait == ack.anc # NoCur /\ ~yNow /\ Echo # "carried"
        \* what x counts y counting it holding: each page's takes, a listing's once its last page reports
        mine == IF Echo = "window" THEN r.rep \cup tookAt ELSE tookAt
        \* LeftVoid: a reply from the start shows the source's history may differ: a member that left
        \* keeps neither its position nor what the source showed of it
        Void(l) == LeftVoid /\ rp.whole /\ mem2[l].st = "out"
        ctd2 == IF Echo = "stream" \/ midList THEN ctd[x]
                ELSE {c \in ctd[x] : c.e \notin {m.e : m \in mine}} \cup mine
    IN
    /\ x \in link
    /\ inflight[x].on
    /\ \A b \in inflight[x].before : st[y].rec.ack[b[1]] = b[2]
    /\ ans[y] = {}
    /\ inflight' = [inflight EXCEPT ![x] = NoReply,
                                    ![y].acks = IF queued THEN [took |-> (@.took \ ack.gone) \cup ack.took,
                                                                gone |-> (@.gone \ ack.took) \cup ack.gone,
                                                                anc |-> IF ack.anc # NoCur THEN ack.anc ELSE @.anc]
                                                ELSE @]
    /\ ctd' = [ctd EXCEPT ![x] = ctd2]
    /\ st' = [st EXCEPT
              ![x] = [s2 EXCEPT
                !.rec.cur = IF ~CursorOnApply THEN @ ELSE IF rp.whole \/ rp.cur.pos > r.cur.pos THEN rp.cur ELSE r.cur,
                !.rec.everCur = TRUE,
                !.rec.mem = [l \in Ls |-> IF Void(l) THEN Mem0 ELSE mem2[l]],
                !.rec.listing = IF rp.more THEN listing2 ELSE [on |-> FALSE, seen |-> {}],
                !.rec.knew = @ \cup {i.e : i \in rp.items},
                !.rec.rj = @ \cup {l \in rp.refused : r.mem[l].st = "join"},
                !.rec.pres = IF TrackPres THEN {e \in Acked(pres2 \cup pend, rp.acks) : ~Void(EL[e])} ELSE @,
                !.rec.apend = {},
                !.rec.rep = IF midList THEN r.rep \cup tookAt ELSE {},
                !.rec.plist = IF TrackPres THEN plist2 ELSE @,
                !.rec.anc = anc2, !.rec.anew = NoCur, !.rec.ancOk = Anchored],
              ![y].rec.pres = IF TrackPres /\ ~queued THEN (IF yWait THEN @ \ ack.gone ELSE Acked(@, ack)) ELSE @,
              ![y].rec.apend = IF ~queued THEN (IF yWait THEN (@ \cup ack.took) ELSE @) \ ack.gone ELSE @,
              ![y].rec.anc = IF ~queued /\ yNow THEN ack.anc ELSE @,
              ![y].rec.anew = IF ~queued /\ ack.anc # NoCur /\ ~yNow THEN ack.anc ELSE @]
    /\ cu' = [cu EXCEPT ![x] = [l \in Ls |-> ~rp.more /\ ~(Rearm /\ rp.stale) /\ mem2[l].st = "stream" /\ l \in rp.asked]]
    /\ dirty' = [dirty EXCEPT ![x] = @ \/ s2.end # st[x].end]
    /\ lostW' = lostW \cup (candidates \ ever)
    /\ UNCHANGED <<link, dialer, active, cloned, ever, written, roles, cnt, unforced, badServe, ans>>

\* A push on the connection: whoever holds a change tells the peer's follow.
Notify(x) ==
    LET y == Other(x, link) IN
    /\ x \in link
    /\ dirty[y]
    /\ dirty' = [dirty EXCEPT ![y] = FALSE]
    /\ cu' = [cu EXCEPT ![x] = [l \in Ls |-> FALSE]]
    /\ inflight' = [inflight EXCEPT ![x].stale = @ \/ inflight[x].on]
    /\ UNCHANGED <<st, link, dialer, active, cloned, ever, written, roles, cnt, unforced, lostW, badServe, ctd, ans>>

\* The shared set, abstracted ------------------------------------------------
Open(y, l) ==
    LET x == Other(y, link) IN
    /\ y \in link
    /\ roles[x][l]
    /\ ~st[y].rec.srv[l]
    /\ ~st[y].rec.ack[l]
    /\ st' = [st EXCEPT ![y].rec.srv[l] = TRUE]
    /\ UNCHANGED <<link, dialer, inflight, active, cloned, cu, dirty, ever, written, roles, cnt, unforced, lostW, badServe, ctd, ans>>

Join(x, l) ==
    /\ x \in link
    /\ st[x].rec.psrv[l]
    /\ ReqStmt => st[x].rec.srv[l]
    /\ st[x].rec.mem[l].st = "out"
    /\ st' = [st EXCEPT ![x].rec.mem[l].st = "join"]
    /\ cu' = [cu EXCEPT ![x][l] = FALSE]
    /\ UNCHANGED <<link, dialer, inflight, active, cloned, dirty, ever, written, roles, cnt, unforced, lostW, badServe, ctd, ans>>

Remove(x, l) ==
    LET y == Other(x, link) IN
    /\ x \in link
    /\ cnt.remove < MaxRemove
    /\ roles[x][l]
    /\ st[y].rec.srv[l] /\ st[y].rec.ack[l]
    /\ roles' = [roles EXCEPT ![x][l] = FALSE]
    /\ st' = [st EXCEPT ![y].rec.srv[l] = FALSE,
                        ![y].rec.mem[l] = IF ReqStmt /\ @.st # "out" THEN [st |-> "out", c |-> OwnPos(st[y].rec, l)] ELSE @]
    /\ cnt' = [cnt EXCEPT !.remove = @ + 1]
    /\ UNCHANGED <<link, dialer, inflight, active, cloned, cu, dirty, ever, written, unforced, lostW, badServe, ctd, ans>>

Regrant(x, l) ==
    /\ ~roles[x][l]
    /\ roles' = [roles EXCEPT ![x][l] = TRUE]
    /\ UNCHANGED <<st, link, dialer, inflight, active, cloned, cu, dirty, ever, written, cnt, unforced, lostW, badServe, ctd, ans>>

\* y's statement of l reaches x, after the reply in flight unless made before y read its Pull: x
\* writes it (its record position moves). A member l stops being shared at x where y closed it,
\* keeping x's own position. Without ReqStmt it is acknowledged at once (y keeps x's position from
\* the answer); with it, x's answer goes, stating x's naming of l, and is read by Answer: x counts
\* its naming told by the answer (nothing acknowledges an answer), so an answer lost with a drop
\* leaves y's record without it until y, its own statement unacknowledged, states it again.
State(x, l) ==
    LET y == Other(x, link)
        open == st[y].rec.srv[l]
        r == st[x].rec
        sx == RecWrite([st[x] EXCEPT !.rec.psrv[l] = open,
                                     !.rec.mem[l] = IF open \/ @.st = "out" THEN @ ELSE [st |-> "out", c |-> OwnPos(r, l)],
                                     !.rec.plist[l] = IF open THEN @ ELSE "none"])
    IN
    /\ x \in link
    /\ ~inflight[x].on \/ <<l, open>> \in inflight[x].before
    /\ open # st[y].rec.ack[l]
    /\ ~\E a \in ans[x] : a.l = l
    \* y's answer stating its naming of l went before this statement: it arrives first
    /\ ~\E a \in ans[y] : a.l = l
    /\ IF ReqStmt
       THEN /\ st' = [st EXCEPT ![x] = [sx EXCEPT !.rec.ack[l] = st[x].rec.srv[l]]]
            /\ ans' = [ans EXCEPT ![x] = @ \cup {[l |-> l, open |-> open, nm |-> st[x].rec.srv[l], pos |-> sx.rec.rpos]}]
       ELSE /\ st' = [st EXCEPT ![x] = sx, ![y].rec.ack[l] = open, ![y].rec.ppos = sx.rec.rpos]
            /\ UNCHANGED ans
    /\ cu' = IF open THEN cu ELSE [cu EXCEPT ![x][l] = FALSE]
    /\ UNCHANGED <<link, dialer, inflight, active, cloned, dirty, ever, written, roles, cnt, unforced, lostW, badServe, ctd>>

\* x's answer reaches y (ReqStmt): the statement of y's it answers is acknowledged, and y writes
\* x's naming of l it states. A member l stops being shared at y where x names it no more.
Answer(y, l) ==
    LET x == Other(y, link)
        r == st[y].rec
    IN
    /\ y \in link
    /\ \E a \in ans[x] :
        /\ a.l = l
        /\ st' = [st EXCEPT ![y] = RecWrite([@ EXCEPT !.rec.ack[l] = a.open, !.rec.ppos = a.pos,
                                                       !.rec.psrv[l] = a.nm,
                                                       !.rec.mem[l] = IF a.nm \/ @.st = "out" THEN @ ELSE [st |-> "out", c |-> OwnPos(r, l)]])]
        /\ ans' = [ans EXCEPT ![x] = @ \ {a}]
        /\ cu' = IF a.nm THEN cu ELSE [cu EXCEPT ![y][l] = FALSE]
    /\ UNCHANGED <<link, dialer, inflight, active, cloned, dirty, ever, written, roles, cnt, unforced, lostW, badServe, ctd>>

\* Local events -------------------------------------------------------------
Write(s, e) ==
    /\ s \in active
    /\ e \notin written
    /\ Author[e] = s \/ (Author[e] = "b" /\ s = "c")
    /\ st' = [st EXCEPT ![s] = LogAdd(@, e)]
    /\ written' = written \cup {e}
    /\ dirty' = [dirty EXCEPT ![s] = s \in link]
    /\ UNCHANGED <<link, dialer, inflight, active, cloned, cu, ever, roles, cnt, unforced, lostW, badServe, ctd, ans>>

Delete(s, e) ==
    /\ s \in active
    /\ cnt.delete < MaxDelete
    /\ e \in st[s].held
    /\ st' = [st EXCEPT ![s] = LogDel(@, e)]
    /\ ever' = ever \cup {e}
    /\ cnt' = [cnt EXCEPT !.delete = @ + 1]
    /\ dirty' = [dirty EXCEPT ![s] = s \in link]
    /\ UNCHANGED <<link, dialer, inflight, active, cloned, cu, written, roles, unforced, lostW, badServe, ctd, ans>>

\* TOMBSTONE_LIFETIME passes for the oldest deletion event. Unfair.
Expire(s) ==
    /\ s \in active
    /\ cnt.expire < MaxExpire
    /\ Dels(st[s]) # {}
    /\ LET ev == CHOOSE d \in Dels(st[s]) : d.pos = MinPos(Dels(st[s]))
       IN st' = [st EXCEPT ![s].log = @ \ {ev}, ![s].tomb = @ \ {ev.e},
                           ![s].hz = IF Trim /\ ev.pos > @ THEN ev.pos ELSE @]
    /\ cnt' = [cnt EXCEPT !.expire = @ + 1]
    /\ UNCHANGED <<link, dialer, inflight, active, cloned, cu, dirty, ever, written, roles, unforced, lostW, badServe, ctd, ans>>

\* A start draws nothing until its first append (Drawn) or record write (RecWrite).
Started(s) == [s EXCEPT !.pend = TRUE, !.rec.rdrawn = FALSE]

\* The connection ends: a unit no longer a member loses its position and what its source showed
\* of it (spec/sync-opens.md §6 Positions). Statements not acknowledged stay to be stated again
\* (StmtKept; else they are forgotten).
Ended(s) ==
    LET out == {l \in Ls : s.rec.mem[l].st = "out"} IN
    [s EXCEPT !.rec.mem = [l \in Ls |-> IF l \in out THEN Mem0 ELSE IF @[l].st = "idle" THEN [@[l] EXCEPT !.st = "join"] ELSE @[l]],
              !.rec.pres = {e \in @ : EL[e] \notin out},
              !.rec.ack = IF StmtKept THEN @ ELSE s.rec.srv,
              !.rec.rj = {}]
EndAll(sts) == [z \in Stores |-> IF z \in link THEN Ended(sts[z]) ELSE sts[z]]

Drop ==
    /\ link # {}
    /\ cnt.drop < MaxDrop
    /\ link' = {}
    /\ st' = EndAll(st)
    /\ inflight' = [s \in Stores |-> NoReply]
    /\ cu' = [s \in Stores |-> [l \in Ls |-> FALSE]]
    /\ dirty' = [s \in Stores |-> FALSE]
    /\ ctd' = IF Echo = "durable" THEN ctd ELSE [s \in Stores |-> {}]
    /\ ans' = [s \in Stores |-> {}]
    /\ cnt' = [cnt EXCEPT !.drop = @ + 1]
    /\ UNCHANGED <<dialer, active, cloned, ever, written, roles, unforced, lostW, badServe>>

Restart(s) ==
    /\ s \in active
    /\ cnt.restart < MaxRestart
    /\ cnt' = [cnt EXCEPT !.restart = @ + 1]
    /\ IF s \in link
       THEN /\ link' = {}
            /\ st' = [EndAll(st) EXCEPT ![s] = Started(@)]
            /\ inflight' = [z \in Stores |-> NoReply]
            /\ cu' = [z \in Stores |-> [l \in Ls |-> FALSE]]
            /\ dirty' = [z \in Stores |-> FALSE]
            /\ ctd' = IF Echo = "durable" THEN ctd ELSE [z \in Stores |-> {}]
            /\ ans' = [z \in Stores |-> {}]
       ELSE /\ st' = [st EXCEPT ![s] = Started(@)]
            /\ UNCHANGED <<link, inflight, cu, dirty, ctd, ans>>
    /\ UNCHANGED <<dialer, active, cloned, ever, written, roles, unforced, lostW, badServe>>

LoseRecord(s) ==
    /\ s \in active
    /\ s \notin link
    /\ cnt.recloss < MaxRecLoss
    /\ st' = [st EXCEPT ![s].rec = Rec0]
    /\ cnt' = [cnt EXCEPT !.recloss = @ + 1]
    /\ UNCHANGED <<link, dialer, inflight, active, cloned, cu, dirty, ever, written, roles, unforced, lostW, badServe, ctd, ans>>

\* The copy is taken at any instant, restored or started later.
Clone ==
    /\ "c" \in Stores
    /\ cnt.clone < MaxClone
    /\ ~cloned
    /\ st' = [st EXCEPT !["c"] = [st["b"] EXCEPT !.seed = 3]]
    /\ cloned' = TRUE
    /\ cnt' = [cnt EXCEPT !.clone = @ + 1]
    /\ UNCHANGED <<link, dialer, inflight, active, cu, dirty, ever, written, roles, unforced, lostW, badServe, ctd, ans>>

Activate ==
    /\ cloned
    /\ "c" \notin active
    /\ UNCHANGED cnt
    /\ active' = IF Retire THEN (active \ {"b"}) \cup {"c"} ELSE active \cup {"c"}
    /\ IF Retire /\ "b" \in link
       THEN /\ link' = {}
            /\ st' = [EndAll(st) EXCEPT !["c"] = Started(@)]
            /\ inflight' = [z \in Stores |-> NoReply]
            /\ cu' = [z \in Stores |-> [l \in Ls |-> FALSE]]
            /\ dirty' = [z \in Stores |-> FALSE]
            /\ ctd' = IF Echo = "durable" THEN ctd ELSE [z \in Stores |-> {}]
            /\ ans' = [z \in Stores |-> {}]
       ELSE /\ st' = [st EXCEPT !["c"] = Started(@)]
            /\ UNCHANGED <<link, inflight, cu, dirty, ctd, ans>>
    /\ UNCHANGED <<dialer, cloned, ever, written, roles, unforced, lostW, badServe>>

\* A record is taken where both hold it and each names the other a position of its record (RecPos);
\* else both make a new one (a dialer finding the listener's naming not of its record drops it
\* and closes: the next connection makes one).
Connect(x, y) ==
    LET same == /\ st[x].rec.rid # 0 /\ st[x].rec.rid = st[y].rec.rid
                /\ RecPos => OfRec(st[x].rec.ppos, st[y].rec) /\ OfRec(st[y].rec.ppos, st[x].rec)
        rid == cnt.rid + 1
        Fresh(s) == [s EXCEPT !.rec = [Rec0 EXCEPT !.rid = rid]]
    IN
    /\ link = {}
    /\ x \in active /\ y \in active
    /\ <<x, y>> \in Dials
    /\ link' = {x, y}
    /\ dialer' = x
    /\ IF same
       THEN /\ st' = [z \in Stores |-> IF z \notin {x, y} THEN st[z]
                        ELSE [st[z] EXCEPT !.rec.ancOk = FALSE, !.rec.rep = {},
                                           !.rec.ack = IF WholeNaming /\ st[Other(z, {x, y})].rec.rpos # st[z].rec.ppos
                                                       THEN [l \in Ls |-> ~st[z].rec.srv[l]] ELSE @,
                                           !.rec.anew = IF Echo = "carried" THEN @ ELSE NoCur,
                                           !.rec.apend = IF Echo = "carried" THEN @ ELSE {}]]
            /\ UNCHANGED cnt
       ELSE /\ st' = [st EXCEPT ![x] = Fresh(@), ![y] = Fresh(@)]
            /\ cnt' = [cnt EXCEPT !.rid = rid]
    /\ ctd' = IF Echo = "durable" THEN ctd ELSE [z \in Stores |-> {}]
    /\ ans' = [z \in Stores |-> {}]
    /\ UNCHANGED <<inflight, active, cloned, cu, dirty, ever, written, roles, unforced, lostW, badServe>>

Honest ==
    \/ \E s \in Stores : Pull(s) \/ Apply(s) \/ Notify(s)
    \/ \E s \in Stores, l \in Ls : Open(s, l) \/ Join(s, l) \/ Regrant(s, l) \/ State(s, l) \/ Answer(s, l)
    \/ \E s \in Stores, e \in Entries : Write(s, e)
    \/ Activate
    \/ \E p \in Dials : Connect(p[1], p[2])

Next ==
    \/ Honest
    \/ \E s \in Stores, e \in Entries : Delete(s, e)
    \/ \E s \in Stores, l \in Ls : Remove(s, l)
    \/ \E s \in Stores : Expire(s) \/ Restart(s) \/ LoseRecord(s)
    \/ Clone
    \/ Drop

Spec == Init /\ [][Next]_vars /\ WF_vars(Honest)

\* Properties, in what a node can observe -------------------------------------
\* (1, 2) No node drops a write nobody deleted.
NoWriteLost == lostW = {}

\* (1, 4) `Synced` per source: L open, caught up, nothing announced. What the
\* source holds of L this node holds, or it was deleted somewhere (a deleted
\* entry a long-absent node keeps is retention's, not sync's).
CaughtUpHolds ==
    \A x \in link : LET y == Other(x, link) IN
      \A l \in Ls :
        (st[x].rec.mem[l].st = "stream" /\ cu[x][l] /\ ~dirty[y]
         /\ st[y].rec.srv[l] /\ ~inflight[x].on)
        => \A e \in st[y].held : EL[e] = l => (e \in st[x].held \/ e \in ever)

\* A deletion the log of a source still holds reaches a node caught up with it.
DeletionsArrive ==
    \A x \in link : LET y == Other(x, link) IN
      \A l \in Ls :
        (st[x].rec.mem[l].st = "stream" /\ cu[x][l] /\ ~dirty[y]
         /\ st[y].rec.srv[l] /\ ~inflight[x].on)
        => \A ev \in Dels(st[y]) : EL[ev.e] = l => ev.e \notin st[x].held

\* Presence (spec/sync-judgement.md §4 `known`): caught up with a source, nothing this node holds
\* as present there is missing there (the direction that would count a body held elsewhere that
\* is not). The other direction does not hold: an entry a restored source holds again (deleted at
\* the original after the backup, its add event compacted away below a cursor read there later)
\* is not shown to a node whose cursor that store still honours.
PresenceSound ==
    \A x \in link : LET y == Other(x, link) IN
      \A l \in Ls :
        (st[x].rec.mem[l].st = "stream" /\ cu[x][l] /\ ~dirty[y]
         /\ st[y].rec.srv[l] /\ ~inflight[x].on)
        => \A e \in st[x].rec.pres : EL[e] = l => e \in st[y].held

\* spec/sync-status.md §1: caught up both ways. x applied y's stream to its end (the pulling
\* half above) and y pulled x's stream to its end and Applied every message served (nothing left
\* to push): then y holds what x holds, or it was deleted somewhere. ServeHalf weakens the
\* serving half for the controls.
ServeDone(x, y, l) ==
    /\ ~dirty[x]
    /\ CASE ServeHalf = "apply" -> cu[y][l]
         [] ServeHalf = "serve" -> cu[y][l] \/ (inflight[y].on /\ ~inflight[y].more /\ ~inflight[y].stale
                                               /\ l \in inflight[y].asked /\ st[y].rec.mem[l].st = "stream")
         [] OTHER -> TRUE
CaughtUpServed ==
    \A x \in link : LET y == Other(x, link) IN
      \A l \in Ls :
        (st[x].rec.mem[l].st = "stream" /\ cu[x][l] /\ ~dirty[y]
         /\ st[y].rec.srv[l] /\ ~inflight[x].on /\ ServeDone(x, y, l))
        => \A e \in st[x].held : EL[e] = l => (e \in st[y].held \/ e \in ever)

\* Presence is complete once both halves are caught up (the knowledge the echo gave): an entry
\* both hold, this node counts its peer holding. A copied store is outside it (as it is outside
\* PresenceSound, the other way round).
PresenceComplete ==
    ~cloned =>
    \A x \in link : LET y == Other(x, link) IN
      \A l \in Ls :
        (st[x].rec.mem[l].st = "stream" /\ cu[x][l] /\ ~dirty[y]
         /\ st[y].rec.srv[l] /\ ~inflight[x].on /\ ServeDone(x, y, l) /\ ~inflight[y].on)
        => \A e \in st[x].held \cap st[y].held : EL[e] = l => e \in st[x].rec.pres

\* (3) Nothing is served for a unit the node has lost its role on.
ServedRole == ~badServe

\* (6) A from-the-start reply happens only when the record or the history is
\* really gone: an ordinary reconnect sends the changes.
ReconnectCost == ~unforced

\* Settling: the connection, all opens and pulls done.
Settled ==
    /\ link # {}
    /\ \A x \in link : LET y == Other(x, link) IN
        /\ ~inflight[x].on
        /\ Told(y)
        /\ ans[x] = {}
        /\ \A l \in Ls : roles[x][l] => st[x].rec.mem[l].st = "stream" /\ cu[x][l]
Settles == <>[]Settled
====
