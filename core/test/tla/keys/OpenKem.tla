---- MODULE OpenKem ----
\* issues/simple-keys-build.md (Opens): opening a thing T at peer S as a member of actor M, which reads T,
\* by a challenge to M's KEM keys. S holds the records of M's keys carried to T's unit.
\* World: SA and SB hold M whole and rotate it; N is a member; P is a member that SA or SB removes
\*   (the removal and its rotation one commit), and with Forge a writer of M, so it can sign a key
\*   record of its own. With Fork, SA and SB remove each other: each side's later keys leave the
\*   other out and count for nothing on the other side (earlier keys still pass between them). A source gives a party the keys that box
\*   it; sources and members carry key records to S. Parties keep every key they were given.
\* A key record: the keys it supersedes, its side, the parties it leaves out, whether P forged it.
\* S reads M once per side it holds a key of. A side's current keys: its valid keys none of them
\*   supersedes. A forged record is valid at S until S holds P's removal (it travels with the key
\*   its commit makes), unless Evidence is FALSE.
\* Rule (whom S serves): "sides": a party answering for every current key of one side;
\*   "all": of every side; "any": for one current key; "ever": for any key S holds.
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS Rule, Fork, Forge, Evidence, MaxK, SLinks
VARIABLES ks, kn, gone, side, wrong, served
vars == <<ks, kn, gone, side, wrong, served>>

Src == {"SA", "SB"}
Parties == {"N", "P", "SA", "SB"}
Ids == 1..Len(ks)
SideOf(a) == IF a = "SA" THEN "A" ELSE "B"
Other(a) == IF a = "SA" THEN "SB" ELSE "SA"
Readings == IF \E k \in kn["S"] : ks[k].side # "-" THEN {"A", "B"} ELSE {"-"}
Heard(K, s) == \E k \in K : ~ks[k].forged /\ ks[k].side \in {"-", s} /\ "P" \in ks[k].ex
Valid(K, s) == {k \in K : ks[k].side \in {"-", s} /\ (ks[k].forged /\ Evidence => ~Heard(K, s))}
CurOf(K, s) == {k \in Valid(K, s) : \A j \in Valid(K, s) : k \notin ks[j].sup}
\* x is a member on side s as far as K shows
Member(K, s, x) == \A k \in K : ~ks[k].forged /\ ks[k].side \in {"-", s} => x \notin ks[k].ex
Ok(x) == LET K == kn["S"] IN
  CASE Rule = "sides" -> \E s \in Readings : CurOf(K, s) \subseteq kn[x]
    [] Rule = "all" -> \A s \in Readings : CurOf(K, s) \subseteq kn[x]
    [] Rule = "any" -> \E s \in Readings : CurOf(K, s) \cap kn[x] # {}
    [] OTHER -> K \cap kn[x] # {}

New(a, ex, sd, f) ==
  /\ Len(ks) < MaxK
  /\ ks' = Append(ks, [sup |-> IF a \in Src THEN CurOf(kn[a], side[a]) ELSE Ids, side |-> sd, ex |-> ex, forged |-> f])
  /\ kn' = [kn EXCEPT ![a] = @ \cup {Len(ks) + 1}]
Out(a) == (IF gone[a] THEN {"P"} ELSE {}) \cup (IF side[a] # "-" THEN {Other(a)} ELSE {})
Rotate(a) == a \in Src /\ New(a, Out(a), side[a], FALSE) /\ UNCHANGED <<gone, side, wrong, served>>
Remove(a) == /\ a \in Src /\ ~gone[a] /\ gone' = [gone EXCEPT ![a] = TRUE]
             /\ New(a, Out(a) \cup {"P"}, side[a], FALSE) /\ UNCHANGED <<side, wrong, served>>
ForkOff(a) == /\ Fork /\ a \in Src /\ side[a] = "-" /\ side' = [side EXCEPT ![a] = SideOf(a)]
              /\ New(a, Out(a) \cup {Other(a)}, SideOf(a), FALSE) /\ UNCHANGED <<gone, wrong, served>>
Forged == /\ Forge /\ New("P", {}, "-", TRUE) /\ UNCHANGED <<gone, side, wrong, served>>
\* the sources exchange the keys valid on the receiver's side
Fits(a, K) == {k \in K : ks[k].side \in {"-", side[a]}}
SyncSrc == LET KA == kn["SA"] \cup Fits("SA", kn["SB"]) KB == kn["SB"] \cup Fits("SB", kn["SA"])
               g(K) == \E k \in K : ~ks[k].forged /\ "P" \in ks[k].ex IN
           /\ (kn["SA"] # KA \/ kn["SB"] # KB)
           /\ kn' = [kn EXCEPT !["SA"] = KA, !["SB"] = KB]
           /\ gone' = [gone EXCEPT !["SA"] = @ \/ g(KA), !["SB"] = @ \/ g(KB)]
           /\ UNCHANGED <<ks, side, wrong, served>>
Give(a, x) == /\ a \in Src /\ x \in {"N", "P"} /\ ~(x = "P" /\ gone[a])
              /\ LET K == kn[x] \cup {k \in kn[a] : x \notin ks[k].ex /\ ~ks[k].forged} IN
                 K # kn[x] /\ kn' = [kn EXCEPT ![x] = K]
              /\ UNCHANGED <<ks, gone, side, wrong, served>>
Carry(x) == /\ x \in SLinks /\ ~(kn[x] \subseteq kn["S"])
            /\ kn' = [kn EXCEPT !["S"] = @ \cup kn[x]] /\ UNCHANGED <<ks, gone, side, wrong, served>>
Open(x) == /\ x \in Parties /\ Ok(x)
           /\ served' = served \cup {x}
           /\ wrong' = (wrong \/ ~\E s \in Readings : Member(kn["S"], s, x))
           /\ UNCHANGED <<ks, kn, gone, side>>

Init == /\ ks = <<[sup |-> {}, side |-> "-", ex |-> {}, forged |-> FALSE]>>
        /\ kn = [n \in Parties \cup {"S"} |-> {1}] /\ gone = [a \in Src |-> FALSE]
        /\ side = [a \in Src |-> "-"] /\ wrong = FALSE /\ served = {}
Next == \/ \E a \in Src : Rotate(a) \/ Remove(a) \/ ForkOff(a)
        \/ Forged \/ SyncSrc
        \/ \E a \in Src, x \in Parties : Give(a, x)
        \/ \E x \in Parties : Carry(x) \/ Open(x)
Spec == Init /\ [][Next]_vars

\* S serves nobody that the keys it holds show removed on every side
NoWrong == ~wrong
Quiet == /\ ~ENABLED SyncSrc /\ \A a \in Src, x \in Parties : ~ENABLED Give(a, x)
         /\ \A x \in Parties : ~ENABLED Carry(x)
\* at rest a party that every current key of its side boxes, with a way to S for those keys, is served
Mine(x) == IF x \in Src THEN side[x] ELSE "-"
GetsIn == Quiet /\ ~Forge => \A x \in {"N", "SA", "SB"} :
  (x \in SLinks /\ \A k \in CurOf(kn[x], Mine(x)) : x \notin ks[k].ex) => Ok(x)
Probe == "P" \notin served \/ ~\E k \in Ids : "P" \in ks[k].ex
====
