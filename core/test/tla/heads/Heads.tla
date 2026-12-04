------------------------------ MODULE Heads ------------------------------
(* A unit's head as its thing's current write epochs (notes/write-authority *)
(* .md, Steps go): no admin-issued step; the rotation commit itself moves  *)
(* the head at every holder that judges it valid, a writer's included.     *)
(* Role writes: rotations of write (rot), a lowering of x carrying a write *)
(* rotation (low, by w1). Each rotation supersedes every epoch its writer  *)
(* counts and boxes its new secret to the writers it knows (x until it     *)
(* holds the lowering). Validity, simplified: honest writers' writes are   *)
(* valid; x's are invalid where the lowering is held, but those its writer *)
(* held (frontier). x, before its lowering, may rotate with a junk key (no *)
(* secret boxed to anyone else); after it, forge rotations. Honest writers *)
(* rotate while a current epoch is one they hold no secret of (junk) or    *)
(* that does not cover a lowering they hold (a rotation concurrent with it *)
(* boxed x). The store s holds role entries (taken on their own signature, *)
(* from any node) and takes a stamp iff its epoch is current there and     *)
(* covers every lowering it holds.                                         *)
(* Rule: "epoch" (the design); controls: "step" (only admin-recorded steps *)
(* move the head, the admin offline: today's spec), "noroster" (the store  *)
(* counts every rotation, author unjudged), "placed" (the store takes a    *)
(* stamp under any valid epoch, superseded or not), "nocover" (any current *)
(* epoch, one that does not cover a held lowering included).               *)
EXTENDS Integers, FiniteSets, Sequences

CONSTANTS Writers, Rule, MaxRot, MaxJunk, MaxForge

VARIABLES W, held, stale, nrot, njunk, nforge
vars == <<W, held, stale, nrot, njunk, nforge>>

X == "x"
S == "s"
Honest == Writers \cup {S}
Nodes == Honest \cup {X}

\* epoch 1: the admin's first epoch, boxed to every writer and x
Init ==
  /\ W = << [k |-> "rot", by |-> "a", sup |-> {}, box |-> Writers \cup {X},
             front |-> {}, deps |-> {}] >>
  /\ held = [n \in Nodes |-> {1}]
  /\ stale = FALSE
  /\ nrot = 0 /\ njunk = 0 /\ nforge = 0

LowIdx(Wv) == IF \E i \in 1..Len(Wv) : Wv[i].k = "low"
              THEN CHOOSE i \in 1..Len(Wv) : Wv[i].k = "low" ELSE 0
LowHeld(n) == LowIdx(W) # 0 /\ LowIdx(W) \in held[n]

Valid(n, i) ==
  \/ Rule = "noroster" /\ n = S
  \/ W[i].by # X
  \/ ~LowHeld(n) \/ i \in W[LowIdx(W)].front

Epochs(n) == {i \in held[n] : Valid(n, i)}
Current(n) == {e \in Epochs(n) : \A f \in Epochs(n) : e \notin W[f].sup}
\* e covers x's lowering: it is the lowering's, or its writer held the lowering
Covers(e) == LowIdx(W) # 0 /\ (e = LowIdx(W) \/ LowIdx(W) \in W[e].deps)
Blocked(n, e) == LowHeld(n) /\ ~Covers(e)
\* what the store takes stamps under
Accept ==
  CASE Rule = "step"    -> {i \in Epochs(S) : W[i].by = "a"}
    [] Rule = "placed"  -> Epochs(S)
    [] Rule = "nocover" -> Current(S)
    [] OTHER            -> {e \in Current(S) : ~Blocked(S, e)}

Add(n, r) ==
  /\ W' = Append(W, r)
  /\ held' = [m \in Nodes |-> IF m \in {n, X} THEN held[m] \cup {Len(W) + 1}
                              ELSE held[m]]

Knows(n) == Writers \cup (IF LowHeld(n) THEN {} ELSE {X})

\* an honest writer rotates (fairly while a current epoch is junk to it)
Rot(n) ==
  /\ nrot < MaxRot
  /\ Add(n, [k |-> "rot", by |-> n, sup |-> Epochs(n), box |-> Knows(n),
             front |-> {}, deps |-> held[n]])
  /\ nrot' = nrot + 1
  /\ UNCHANGED <<stale, njunk, nforge>>
Due(n) == \E e \in Current(n) : n \notin W[e].box \/ Blocked(n, e)
RotDue(n) ==
  /\ Due(n)
  /\ Add(n, [k |-> "rot", by |-> n, sup |-> Epochs(n), box |-> Knows(n),
             front |-> {}, deps |-> held[n]])
  /\ UNCHANGED <<stale, nrot, njunk, nforge>>

Lower ==
  /\ LowIdx(W) = 0 /\ "w1" \in Writers
  /\ Add("w1", [k |-> "low", by |-> "w1", sup |-> Epochs("w1"),
                box |-> Writers, front |-> {i \in held["w1"] : W[i].by = X},
                deps |-> held["w1"]])
  /\ UNCHANGED <<stale, nrot, njunk, nforge>>

\* x as a writer: a junk rotation (its key's secret boxed to nobody else)
Junk ==
  /\ njunk < MaxJunk /\ LowIdx(W) = 0
  /\ Add(X, [k |-> "rot", by |-> X, sup |-> Epochs(X), box |-> {X},
             front |-> {}, deps |-> {}])
  /\ njunk' = njunk + 1
  /\ UNCHANGED <<stale, nrot, nforge>>

\* x after its lowering: forged rotations
Forge ==
  /\ nforge < MaxForge /\ LowIdx(W) # 0
  /\ Add(X, [k |-> "rot", by |-> X, sup |-> 1..Len(W), box |-> {X},
             front |-> {}, deps |-> 1..Len(W)])
  /\ nforge' = nforge + 1
  /\ UNCHANGED <<stale, nrot, njunk>>

\* x presents a stamp under an epoch whose secret it holds, the store
\* holding its lowering (the only stamps the properties read)
StampX ==
  /\ LowHeld(S) /\ ~stale
  /\ \E e \in held[X] : X \in W[e].box /\ e \in Accept
  /\ stale' = TRUE
  /\ UNCHANGED <<W, held, nrot, njunk, nforge>>

\* causal gossip of role writes; x hands its writes to anyone
Deliver(m, n) ==
  /\ n # X /\ m # n
  /\ \E i \in held[m] \ held[n] :
       /\ W[i].deps \subseteq held[n]
       /\ held' = [held EXCEPT ![n] = @ \cup {i}]
  /\ UNCHANGED <<W, stale, nrot, njunk, nforge>>

Next ==
  \/ \E n \in Writers : Rot(n) \/ RotDue(n)
  \/ Lower \/ Junk \/ Forge \/ StampX
  \/ \E m \in Nodes, n \in Nodes : Deliver(m, n)

Fair ==
  /\ \A m \in Honest, n \in Honest : WF_vars(Deliver(m, n))
  /\ \A n \in Writers : WF_vars(RotDue(n))

Spec == Init /\ [][Next]_vars /\ Fair

\* the store, holding x's lowering, takes no stamp of x
NoStale == ~stale
\* honest nodes holding the same role writes count the same epochs
HeadFn == \A n, m \in Honest : held[n] = held[m] => Current(n) = Current(m)
\* with no admin ever acting, the store comes to agree with the writers and
\* to take their stamps, junk keys and forgeries notwithstanding
Follow == <>[](\A n \in Writers : Current(S) = Current(n)
                  /\ \E e \in Accept : n \in W[e].box)
=============================================================================
