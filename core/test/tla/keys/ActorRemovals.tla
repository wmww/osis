---- MODULE ActorRemovals ----
\* issues/simple-keys-build.md (Actors, carried): how a removal inside actor I that makes no new key
\* (a sync-only member, a writer lowered to read) reaches the holders of a thing A that I holds a
\* role on. B holds A and is no member of I: it judges a party's stated path from the writes on
\* I's roster it holds, newest by key (the walk), as every holder of A does.
\* World: I's admins A1, A2 (and with MayGrant a member G that may only give) give and end P and Q,
\*   each on what it holds; they sync pairwise. An admin serves a party it holds as a member that
\*   party's writes. A party shows B its gives (never its ends: it may be hostile) and B answers.
\*   Admins are also on A: they carry to B (through R, a member of an actor between, with Relay).
\* Carry: "none" (B learns only what a party shows), "use" (a carrier gives the writes it holds on
\*   parties the receiver holds a write of: evidence kept current), "eager" (every end it holds),
\*   "enc" (every end, sealed so that B opens one only for a party that showed itself),
\*   "rootAll" / "rootAny" (candidate 1: each admin signs a version of the member set naming the
\*   versions it held; B accepts a party in every / any head version it holds).
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Carry, MaxW, Relay, MayGrant
VARIABLES log, held, vers, vheld, shown, sealed, hbR, hb, hs, late, lateS, lock, acc
vars == <<log, held, vers, vheld, shown, sealed, hbR, hb, hs, late, lateS, lock, acc>>

Admins == {"A1", "A2"}
Parties == {"P", "Q"}
RH == Admins \cup (IF MayGrant THEN {"G"} ELSE {})
Nodes == RH \cup Parties \cup {"B", "R"}
Root == Carry \in {"rootAll", "rootAny"}
MaxS(S) == CHOOSE x \in S : \A y \in S : y <= x
On(H, x) == {i \in H : log[i].who = x}
Mem(H, x) == On(H, x) # {} /\ log[MaxS(On(H, x))].k = "give"
Ends(H) == {i \in H : log[i].k = "end"}
Gives(H) == {i \in H : log[i].k = "give"}
Seen(H) == {log[i].who : i \in H}
RECURSIVE Anc(_)
Anc(v) == vers[v].par \cup UNION {Anc(p) : p \in vers[v].par}
Heads(V) == {v \in V : \A u \in V : v \notin Anc(u)}
MemSet(H) == {x \in Parties : Mem(H, x)}
\* the version admin a signs once it holds H and versions V, or none where its newest says the same
NewVer(H, V) == LET hd == Heads(V) IN
  IF Root /\ ~(Cardinality(hd) = 1 /\ \A v \in hd : vers[v].mem = MemSet(H))
  THEN <<[mem |-> MemSet(H), par |-> hd]>> ELSE <<>>

Write(a, k, x) ==
  /\ Len(log) < MaxW /\ (k = "give") = ~Mem(held[a], x) /\ (a = "G" => k = "give")
  /\ LET i == Len(log) + 1 H == held[a] \cup {i} IN
     /\ log' = Append(log, [k |-> k, who |-> x, by |-> a])
     /\ held' = [held EXCEPT ![a] = H]
     /\ LET nv == IF a \in Admins THEN
                    (IF Root THEN <<[mem |-> (MemSet(held[a]) \ {x}) \cup (IF k = "give" THEN {x} ELSE {}),
                                     par |-> Heads(vheld[a])]>> ELSE <<>>) ELSE <<>> IN
        /\ vers' = vers \o nv
        /\ vheld' = IF nv = <<>> THEN vheld ELSE [vheld EXCEPT ![a] = @ \cup {Len(vers) + 1}]
  /\ UNCHANGED <<shown, sealed, hbR, hb, hs, late, lateS, lock, acc>>

Sync(a, b) ==
  /\ a \in RH /\ b \in RH /\ a # b
  /\ LET H == held[a] \cup held[b] V == vheld[a] \cup vheld[b]
         nv == IF a \in Admins THEN NewVer(H, V) ELSE <<>>
         V2 == IF nv = <<>> THEN V ELSE V \cup {Len(vers) + 1} IN
     /\ (held[a] # H \/ held[b] # H \/ vheld[a] # V2 \/ vheld[b] # V)
     /\ held' = [held EXCEPT ![a] = H, ![b] = H]
     /\ vers' = vers \o nv
     /\ vheld' = [vheld EXCEPT ![a] = V2, ![b] = V]
  /\ UNCHANGED <<log, shown, sealed, hbR, hb, hs, late, lateS, lock, acc>>

Serve(a, x) ==
  /\ a \in RH /\ x \in Parties /\ Mem(held[a], x)
  /\ LET H == held[x] \cup On(held[a], x) V == vheld[x] \cup vheld[a] IN
     /\ (H # held[x] \/ V # vheld[x])
     /\ held' = [held EXCEPT ![x] = H] /\ vheld' = [vheld EXCEPT ![x] = V]
  /\ UNCHANGED <<log, vers, shown, sealed, hbR, hb, hs, late, lateS, lock, acc>>

Show(x) ==
  /\ x \in Parties /\ Gives(held[x]) # {}
  /\ \E sub \in SUBSET vheld[x] :
     LET G == Gives(held[x])
         HB == held["B"] \cup G
         VB == vheld["B"] \cup sub
         Open == HB \cup (IF Carry = "enc" THEN On(sealed, x) ELSE {})
         ok == CASE Carry = "rootAll" -> VB # {} /\ \A v \in Heads(VB) : x \in vers[v].mem
                 [] Carry = "rootAny" -> \E v \in Heads(VB) : x \in vers[v].mem
                 [] OTHER -> Mem(Open, x)
         stale(S) == On(S, x) # {} /\ ~Mem(S \cup G, x)
     IN /\ held' = [held EXCEPT !["B"] = HB] /\ vheld' = [vheld EXCEPT !["B"] = VB]
        /\ shown' = shown \cup {x}
        /\ late' = (late \/ (ok /\ stale(hb)))
        /\ lateS' = (lateS \/ (ok /\ stale(hs)))
        /\ lock' = (lock \/ (~ok /\ sub = vheld[x] /\ On(Ends(1..Len(log)), x) = {}))
        /\ acc' = (acc \/ ok)
  /\ UNCHANGED <<log, vers, sealed, hbR, hb, hs>>

\* d carries to t what the rule says; R and B also exchange what B was shown
Pair(d, t) == IF Relay THEN (d \in Admins /\ t = "R") \/ (d = "R" /\ t = "B") ELSE d \in Admins /\ t = "B"
CarryTo(d, t) ==
  /\ Pair(d, t)
  /\ LET back == IF d = "R" THEN held["R"] \cup held["B"] ELSE held[d]
         give == CASE Carry = "use" -> {i \in back : log[i].who \in Seen(held[t])}
                   [] Carry = "eager" -> Ends(back)
                   [] Carry = "enc" -> IF t = "B" THEN {} ELSE Ends(back)
                   [] OTHER -> {}
         heard == IF d = "R" THEN hbR ELSE held[d]
     IN /\ held' = [held EXCEPT ![t] = @ \cup give, ![d] = back]
        /\ vheld' = IF Root THEN [vheld EXCEPT ![t] = @ \cup vheld[d]] ELSE vheld
        /\ sealed' = IF Carry = "enc" /\ t = "B" THEN sealed \cup Ends(back) ELSE sealed
        /\ hbR' = IF t = "R" THEN hbR \cup heard ELSE hbR
        /\ hb' = IF t = "B" THEN hb \cup heard ELSE hb
        /\ hs' = IF t = "B" THEN hs \cup {e \in heard : log[e].who \in Seen(held["B"])} ELSE hs
  /\ UNCHANGED <<log, vers, shown, late, lateS, lock, acc>>

Init == /\ log = <<>> /\ held = [n \in Nodes |-> {}] /\ vers = <<>> /\ vheld = [n \in Nodes |-> {}]
        /\ shown = {} /\ sealed = {} /\ hbR = {} /\ hb = {} /\ hs = {}
        /\ late = FALSE /\ lateS = FALSE /\ lock = FALSE /\ acc = FALSE
Next == \/ \E a \in RH, k \in {"give", "end"}, x \in Parties : Write(a, k, x)
        \/ \E a, b \in RH : Sync(a, b)
        \/ \E a \in RH, x \in Parties : Serve(a, x)
        \/ \E x \in Parties : Show(x)
        \/ \E d, t \in Nodes : CarryTo(d, t)
Spec == Init /\ [][Next]_vars

\* B accepts x only where x is a member by its gives and all that the carriers held when they
\* last synced with B
HeardStops == ~late
\* the same, counting only a sync made after B first held a write on x
SeenStops == ~lateS
\* B never refuses a party that shows all it holds while no end of it exists anywhere
NeverRefused == ~lock
\* B holds in the clear no write on a party that has not shown itself
Private == \A i \in held["B"] : log[i].who \in shown
Probe == ~acc
====
