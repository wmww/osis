---- MODULE ForkFilter ----
\* A fork as a filter (notes/forks-design.md): a node's side selects which
\* held commits exist for it; every other rule (validity, keys, re-seals,
\* passing on) runs unchanged over what exists.
\* Account X (nodes P, Q): P removes Q (rp; X's keyset xp, made with it,
\* carries it), Q removes P backdated (rq; xq carries it). Y's direct writers
\* Bob and Carol learn lowerings, X's keysets and Y's epochs in any order,
\* take the side of the first lowering they hold (held first), and may switch
\* once they hold both (Switch, up to MaxSw times each).
\* The filter at n: the other side's lowering is dropped, and with it every
\* commit naming a dropped one (Closure): a keyset carrying it, an epoch
\* carrying it (a rotation carries the lowerings its rotator applies; Carry:
\* the filter reads that)
\* or boxing a holder at a dropped keyset (BoxName), an epoch listing a
\* dropped epoch, a re-seal or grant boxing at a dropped keyset (BoxName),
\* and a write naming a dropped epoch in its header (Bind).
\* A keyset goes only once every commit writing it goes: with Rewrite, rq
\* also re-writes X's pre-fork keyset x1 (keysets are public; a backdated
\* hostile copy). AnyWriter (a control): a keyset goes with any commit
\* writing it.
\* The closure starts from the lowering sided against and from the lowerings
\* contested by the one sided with that apply where found: with Void, Q's
\* earlier lowering rv (its keyset xv carries it), left out of rp's list, is
\* voided wherever rp applies, so siding with rp contests it but the walk
\* drops it anyway; Y's epochs rotated while it applied carry it. StartAll (a
\* control): the closure starts from rv too.
\* OwnKept (a control): a node's own epochs are never dropped there, so a
\* switch keeps them.
\* X holds read on Y from the start (Grant = "pre"), or Bob grants it once
\* he has a side (Grant = "bob": a grant boxing X at Bob's keyset of X into
\* his current epochs; at a node where the grant does not exist X holds
\* nothing on Y).
\* Ordinary rules over what exists: an epoch is current where no existing
\* epoch lists it; X's keyset x1 is stale once a lowering applies, a keyset
\* of the side whose lowering does not apply is invalid; an epoch boxing X
\* at a stale or invalid keyset, or missing a lowering the node applies (X a
\* holder from the start), is blocked; a rotation is due when every
\* current epoch is blocked; an epoch leaving X out gets X re-sealed at the
\* node's usable keyset; nobody writes under a blocked epoch; passing on
\* (spec/crypto.md \S 5): a node re-encrypts another's existing write it
\* opened under its own current epoch.
EXTENDS Naturals, FiniteSets

CONSTANTS Closure, Carry, BoxName, Bind, PassOn, OwnKept, Rewrite, AnyWriter, Void, StartAll,
          Grant, MaxW, MaxR, MaxSw, QY

YN == {"Bob", "Carol"}
Both == {"rp", "rq"}
Lows == IF Void THEN Both \cup {"rv"} ELSE Both
XKeys == IF Void THEN {"x1", "xp", "xq", "xv"} ELSE {"x1", "xp", "xq"}
Party(s) == IF s = "p" THEN "P" ELSE "Q"
Other(s) == IF s = "p" THEN "q" ELSE "p"
SideOf(l) == IF l = "rp" THEN "p" ELSE "q"
KCar(k) == IF k = "xp" THEN {"rp"} ELSE IF k = "xq" THEN {"rq"} ELSE IF k = "xv" THEN {"rv"} ELSE {}
\* the commits writing each keyset ("x0": X's first rotation)
Writers(k) == IF k = "x1" THEN {"x0"} \cup (IF Rewrite THEN {"rq"} ELSE {}) ELSE KCar(k)
KeysOf(x) == IF x = "P" THEN {"x1", "xp"} ELSE {"x1", "xq", "xv"}

VARIABLES ye,   \* Y's epochs: index -> [by, lists, xbox, carries]
          re,   \* boxes to X at existing epochs: [e, k] (re-seals, grant)
          gr,   \* Bob's grant to X on Y: [k, s (Bob's side)], k "none" until made
          hy,   \* per node: epochs of Y held
          hl,   \* per node: lowerings held
          hk,   \* per node: X keysets held (x1 always)
          hg,   \* per node: holds the grant
          side, \* per node: "p", "q" or "none"
          sw,   \* per node: switches made
          wr,   \* writes: [id, w, e, ks (side known at writing), rs (side, Y in reach)]
          cp,   \* copies: [id, e]
          nr    \* per node: rotations of Y

vars == <<ye, re, gr, hy, hl, hk, hg, side, sw, wr, cp, nr>>

Len(f) == Cardinality(DOMAIN f)
Ext(f, x) == [i \in 1..Len(f) + 1 |-> IF i <= Len(f) THEN f[i] ELSE x]

\* --- the filter (the fork subsystem's one output) ---
Rej(n) == IF side[n] = "p" THEN {"rq"} ELSE IF side[n] = "q" THEN {"rp"} ELSE {}
\* where the closure starts: what is sided against, and (StartAll) rv where rp's side contests it
Start(n) == Rej(n) \cup (IF StartAll /\ side[n] = "p" /\ "rv" \in hl[n] THEN {"rv"} ELSE {})
KDrop(n, k) == Closure /\ Writers(k) # {} /\ IF AnyWriter THEN Writers(k) \cap Start(n) # {} ELSE Writers(k) \subseteq Start(n)
RECURSIVE EDrop(_, _)
EDrop(n, e) == Closure /\ ~(OwnKept /\ ye[e].by = n) /\ ( (Carry /\ ye[e].carries \cap Start(n) # {})
                            \/ (BoxName /\ KDrop(n, ye[e].xbox))
                            \/ \E j \in ye[e].lists : EDrop(n, j) )
ExE(n, e) == e \in hy[n] /\ ~EDrop(n, e)
ExBox(n, r) == ExE(n, r.e) /\ r.k \in hk[n] /\ ~(BoxName /\ KDrop(n, r.k))
ExGrant(n) == hg[n] /\ gr.k \in hk[n] /\ ~(BoxName /\ KDrop(n, gr.k))
ExW(n, c) == c.e \in hy[n] /\ (Bind => ~EDrop(n, c.e))

\* --- ordinary rules over what exists ---
\* rv is void wherever rp applies (rp's list leaves it out)
App(n) == LET a == hl[n] \ Rej(n) IN IF "rp" \in a THEN a \ {"rv"} ELSE a
Holder(n) == Grant = "pre" \/ ExGrant(n)
KOk(n, k) == IF k = "x1" THEN App(n) = {}
             ELSE IF k = "xv" THEN /\ k \in hk[n] /\ ~KDrop(n, k)
                                   /\ App(n) = {"rv"}
             ELSE /\ k \in hk[n] /\ ~KDrop(n, k)
                  /\ (IF k = "xp" THEN "rq" ELSE "rp") \notin App(n)
KBad(n, k) == k # "none" /\ ~KOk(n, k)
SealK(n) == IF KOk(n, "xp") THEN "xp" ELSE IF KOk(n, "xq") THEN "xq"
            ELSE IF KOk(n, "xv") THEN "xv" ELSE IF KOk(n, "x1") THEN "x1" ELSE "none"
Cur(n) == {e \in hy[n] : ExE(n, e) /\ ~\E j \in hy[n] : ExE(n, j) /\ e \in ye[j].lists}
XBoxes(n, e) == ({ye[e].xbox} \cup {r.k : r \in {r \in re : r.e = e /\ ExBox(n, r)}}) \ {"none"}
\* an epoch is blocked where it boxes X at a stale or invalid keyset, or, X a
\* holder when the lowerings were made, misses one the node applies
Blocked(n, e) == Holder(n) /\ ( (\E k \in XBoxes(n, e) : KBad(n, k))
                               \/ (Grant = "pre" /\ App(n) \ ye[e].carries # {}) )
LeftOut(n, e) == Holder(n) /\ XBoxes(n, e) = {}
Due(n) == \A e \in Cur(n) : Blocked(n, e)
ResealDue(n) == SealK(n) # "none" /\ \E e \in Cur(n) : LeftOut(n, e)

Learn(n, ls) ==
  /\ hl' = [hl EXCEPT ![n] = @ \cup ls]
  /\ side' = [side EXCEPT ![n] = IF @ = "none" /\ ls \cap Both # {} THEN SideOf(CHOOSE l \in ls \cap Both : TRUE) ELSE @]

Rot(n) ==
  /\ Due(n) /\ nr[n] < MaxR
  /\ ye' = Ext(ye, [by |-> n, lists |-> Cur(n),
                    xbox |-> IF Holder(n) THEN SealK(n) ELSE "none",
                    carries |-> App(n)])
  /\ hy' = [hy EXCEPT ![n] = @ \cup {Len(ye) + 1}]
  /\ nr' = [nr EXCEPT ![n] = @ + 1]
  /\ UNCHANGED <<re, gr, hl, hk, hg, side, sw, wr, cp>>

Reseal(n) ==
  /\ \E e \in Cur(n) : LeftOut(n, e) /\ SealK(n) # "none" /\
       re' = re \cup {[e |-> e, k |-> SealK(n)]}
  /\ UNCHANGED <<ye, gr, hy, hl, hk, hg, side, sw, wr, cp, nr>>

GrantX ==
  /\ Grant = "bob" /\ gr.k = "none" /\ side["Bob"] # "none"
  /\ SealK("Bob") \in {"xp", "xq"}
  /\ gr' = [k |-> SealK("Bob"), s |-> side["Bob"]]
  /\ hg' = [hg EXCEPT !["Bob"] = TRUE]
  /\ re' = re \cup {[e |-> e, k |-> SealK("Bob")] : e \in Cur("Bob")}
  /\ UNCHANGED <<ye, hy, hl, hk, side, sw, wr, cp, nr>>

Write(n) ==
  /\ Cardinality({c \in wr : c.w = n}) < MaxW
  /\ \E e \in Cur(n) : ~Blocked(n, e) /\
       wr' = wr \cup {[id |-> Cardinality(wr) + 1, w |-> n, e |-> e, ks |-> side[n],
                       rs |-> IF Holder(n) THEN side[n] ELSE "none"]}
  /\ UNCHANGED <<ye, re, gr, hy, hl, hk, hg, side, sw, cp, nr>>

Pass(n) ==
  /\ PassOn
  /\ \E c \in wr, e \in Cur(n) :
       /\ c.w # n /\ ExW(n, c) /\ ExE(n, c.e) /\ ~Blocked(n, e) /\ e # c.e
       /\ [id |-> c.id, e |-> e] \notin cp
       /\ cp' = cp \cup {[id |-> c.id, e |-> e]}
  /\ UNCHANGED <<ye, re, gr, hy, hl, hk, hg, side, sw, wr, nr>>

Switch(n) ==
  /\ Both \subseteq hl[n] /\ sw[n] < MaxSw
  /\ side' = [side EXCEPT ![n] = Other(@)]
  /\ sw' = [sw EXCEPT ![n] = @ + 1]
  /\ UNCHANGED <<ye, re, gr, hy, hl, hk, hg, wr, cp, nr>>

\* an epoch arrives with the keyset its box names and the lowerings it carries
DeliverY(n) == \E e \in (1..Len(ye)) \ hy[n] :
  /\ ye[e].lists \subseteq hy[n] /\ ye[e].xbox \in hk[n] \cup {"none"}
  /\ hy' = [hy EXCEPT ![n] = @ \cup {e}]
  /\ Learn(n, ye[e].carries)
  /\ UNCHANGED <<ye, re, gr, hk, hg, sw, wr, cp, nr>>
\* a box arrives with the keyset it names; a keyset of X arrives with the lowering it carries (spec/crypto.md \S 4 Carried)
DeliverK(n) == \E k \in XKeys \ hk[n] :
  /\ hk' = [hk EXCEPT ![n] = @ \cup {k}]
  /\ Learn(n, KCar(k))
  /\ UNCHANGED <<ye, re, gr, hy, hg, sw, wr, cp, nr>>
DeliverL(n) == \E l \in Lows \ hl[n] :
  /\ Learn(n, {l})
  /\ UNCHANGED <<ye, re, gr, hy, hk, hg, sw, wr, cp, nr>>
DeliverG(n) ==
  /\ gr.k # "none" /\ ~hg[n] /\ gr.k \in hk[n]
  /\ hg' = [hg EXCEPT ![n] = TRUE]
  /\ UNCHANGED <<ye, re, gr, hy, hl, hk, side, sw, wr, cp, nr>>

Init ==
  /\ ye = [i \in {1} |-> [by |-> "0", lists |-> {}, carries |-> {},
                          xbox |-> IF Grant = "pre" THEN "x1" ELSE "none"]]
  /\ re = {}
  /\ gr = [k |-> "none", s |-> "none"]
  /\ hy = [n \in YN |-> {1}]
  /\ hl = [n \in YN |-> {}]
  /\ hk = [n \in YN |-> {"x1"}]
  /\ hg = [n \in YN |-> FALSE]
  /\ side = [n \in YN |-> "none"]
  /\ sw = [n \in YN |-> 0]
  /\ wr = {}
  /\ cp = {}
  /\ nr = [n \in YN |-> 0]

Next == \/ GrantX
        \/ \E n \in YN : Rot(n) \/ Reseal(n) \/ Write(n) \/ Pass(n) \/ Switch(n)
                         \/ DeliverY(n) \/ DeliverK(n) \/ DeliverL(n) \/ DeliverG(n)
Spec == Init /\ [][Next]_vars

\* --- properties ---
RECURSIVE Hist(_)
Hist(S) == LET T == S \cup UNION {ye[e].lists : e \in S} IN IF T = S THEN S ELSE Hist(T)
\* what X's node x opens: epochs boxing X at a keyset of x, and their history
Opens(x) == Hist({e \in DOMAIN ye : ye[e].xbox \in KeysOf(x)} \cup {r.e : r \in {r \in re : r.k \in KeysOf(x)}})
Reads(x, c) == c.e \in Opens(x) \/ \E k \in cp : k.id = c.id /\ k.e \in Opens(x)

\* NoLeak: a write made on a side while the fight reaches Y at its writer is
\* read by no party that side removed, whatever the writer does later
NoLeak == \A c \in wr : c.rs # "none" => ~Reads(Party(Other(c.rs)), c)
\* NoTake: Bob's grant to X, made on a side, hands the party that side
\* removed nothing written once its writer had a side (a grant to a forked
\* holder on a thing the fight did not reach)
NoTake == gr.k # "none" => \A c \in wr : c.ks # "none" => ~Reads(Party(Other(gr.s)), c)
\* OnlyOther: a node's side takes out only commits of the other side: an
\* epoch carrying the other side's lowering, boxing X at its keyset, or
\* listing such an epoch
RECURSIVE Of(_, _)
Of(s, e) == \/ (IF s = "p" THEN "rp" ELSE "rq") \in ye[e].carries
            \/ ye[e].xbox = (IF s = "p" THEN "xp" ELSE "xq")
            \/ \E j \in ye[e].lists : Of(s, j)
OnlyOther == \A n \in YN, e \in DOMAIN ye : side[n] # "none" /\ e \in hy[n] /\ EDrop(n, e) => Of(Other(side[n]), e)
\* Quiet: rotations per node bounded
Quiet == \A n \in YN : nr[n] <= QY
AllHeld == \A n \in YN : hy[n] = DOMAIN ye /\ hl[n] = Lows /\ hk[n] = XKeys
                         /\ (gr.k # "none" => hg[n])
Settled == AllHeld /\ \A n \in YN : ~Due(n) /\ ~ResealDue(n)
\* Kept: settled, the pre-fork epoch is in every node's current history
Kept == Settled => \A n \in YN : 1 \in Hist(Cur(n))
\* LiveW: settled, every node (switched or not) can write
LiveW == Settled => \A n \in YN : \E e \in Cur(n) : ~Blocked(n, e)
\* Readable: settled, every write existing at n is readable by n's later holders
Readable == Settled => \A n \in YN, c \in wr :
              ExW(n, c) => (c.e \in Hist(Cur(n)) \/ \E k \in cp : k.id = c.id /\ k.e \in Hist(Cur(n)))
\* Clean (one side per party): settled, no write made on the other side of a
\* fight reaching Y exists at n, but one under a shared epoch (one carrying no
\* lowering: made before its rotator held one): those count on both sides
Clean == Settled => \A n \in YN, c \in wr :
           ExW(n, c) /\ ye[c.e].carries # {} => c.rs \in {"none", side[n]}
====
