---- MODULE StoreStamps ----
\* issues/simple-keys-build.md (Blind stores): what blind stores of thing T take and keep around
\* the removal of writer W. A stamp is its writer's own signature with its path; a store reads T's
\* roster and no content.
\* World: stores B1 and B2 (B2 starts empty: it joins late). V writes T, reads it, and removes W.
\*   Contents: "v" (V's), "w" (W's, made before its removal and listed by it: valid), "x" (made by
\*   W after its removal: invalid, which only a reader can tell), "d" (a write to a thing T's kept
\*   unit carries, by D, who holds only sync on T: valid), "j" (junk from a hostile sync holder).
\*   A blob is a content at a generation: logging a content again after a delete makes the next.
\*   W, removed, stamps "x" and deletes entries wherever it is still taken for a writer.
\* A store takes a stamp of W: Accept "now": only while it holds no removal of W; "date": always
\*   (the stamp claims a time before the removal); "relay": from W as "now", from a store always.
\* V, syncing with a store, stamps every valid content the store lacks (with Restamp, W's too),
\*   deletes "x" and "j", and stamps "d" out of the deposit bucket (Budget entries per store).
\* RolesFirst: a sync hands over role writes (the removal) before any stamp or delete is judged.
EXTENDS Naturals, FiniteSets
CONSTANTS Accept, Restamp, RolesFirst, Budget, DV, MaxG, MaxActs
VARIABLES ent, dep, tomb, heard, removed, vhas, wacts, junk, lateTake, over
vars == <<ent, dep, tomb, heard, removed, vhas, wacts, junk, lateTake, over>>

Stores == {"B1", "B2"}
ValidC == {"v", "w", "d"}
Has(s, c) == \E e \in ent[s] : e.c = c
Blob(e) == <<e.c, e.g>>
Free(s, c) == {g \in 0..MaxG : <<c, g>> \notin tomb[s]}
Least(S) == CHOOSE g \in S : \A h \in S : g <= h

Remove == ~removed /\ removed' = TRUE /\ UNCHANGED <<ent, dep, tomb, heard, vhas, wacts, junk, lateTake, over>>
\* role writes alone pass between stores
Roles(a, b) == /\ heard[a] /\ ~heard[b] /\ heard' = [heard EXCEPT ![b] = TRUE]
               /\ UNCHANGED <<ent, dep, tomb, removed, vhas, wacts, junk, lateTake, over>>
Pull(a, b) ==
  LET h == heard[b] \/ (RolesFirst /\ heard[a])
      take == {e \in ent[a] : /\ Blob(e) \notin tomb[b] /\ \A f \in ent[b] : Blob(f) # Blob(e)
                              /\ (e.by = "V" \/ ~h \/ Accept # "now")}
      dp == IF dep[b] = {} /\ Budget > 0 THEN {c \in dep[a] : ~Has(b, c)} ELSE {} IN
  /\ a # b /\ (take # {} \/ dp # {} \/ h # heard[b])
  /\ ent' = [ent EXCEPT ![b] = @ \cup take]
  /\ \E c \in dp \cup {"-"} : (dp # {} => c # "-") /\ dep' = [dep EXCEPT ![b] = IF c = "-" THEN @ ELSE {c}]
  /\ heard' = [heard EXCEPT ![b] = h]
  /\ lateTake' = (lateTake \/ (h /\ \E e \in take : e.by = "W"))
  /\ UNCHANGED <<tomb, removed, vhas, wacts, junk, over>>
WStamp(s) ==
  /\ removed /\ wacts < MaxActs /\ wacts' = wacts + 1 /\ ~Has(s, "x") /\ <<"x", 0>> \notin tomb[s]
  /\ (~heard[s] \/ Accept = "date")
  /\ ent' = [ent EXCEPT ![s] = @ \cup {[c |-> "x", g |-> 0, by |-> "W"]}]
  /\ lateTake' = (lateTake \/ heard[s])
  /\ UNCHANGED <<dep, tomb, heard, removed, vhas, junk, over>>
WDelete(s, e) ==
  /\ removed /\ wacts < MaxActs /\ wacts' = wacts + 1 /\ e \in ent[s] /\ ~heard[s]
  /\ ent' = [ent EXCEPT ![s] = @ \ {e}] /\ tomb' = [tomb EXCEPT ![s] = @ \cup {Blob(e)}]
  /\ UNCHANGED <<dep, heard, removed, vhas, junk, lateTake, over>>
VLog(s) ==
  LET got == vhas \cup (dep[s] \cap {"d"})
      mine == {c \in got : Restamp \/ c # "w"}
      lack == {c \in mine : ~Has(s, c)}
      bad == {e \in ent[s] : e.c = "x"}
      full == \E c \in lack : Free(s, c) = {}
      add == {[c |-> c, g |-> Least(Free(s, c)), by |-> "V"] : c \in {c \in lack : Free(s, c) # {}}}
      h == heard[s] \/ (RolesFirst /\ removed) IN
  /\ (lack # {} \/ bad # {} \/ dep[s] # {} \/ h # heard[s] \/ got # vhas)
  /\ ent' = [ent EXCEPT ![s] = (@ \ bad) \cup add]
  /\ tomb' = [tomb EXCEPT ![s] = @ \cup {Blob(e) : e \in bad}]
  /\ dep' = [dep EXCEPT ![s] = {}] /\ vhas' = got /\ heard' = [heard EXCEPT ![s] = h]
  /\ over' = (over \/ full)
  /\ UNCHANGED <<removed, wacts, junk, lateTake>>
Deposit(s) == /\ Budget > 0 /\ dep[s] = {} /\ ~Has(s, "d") /\ dep' = [dep EXCEPT ![s] = {"d"}]
              /\ UNCHANGED <<ent, tomb, heard, removed, vhas, wacts, junk, lateTake, over>>
Junk(s) == /\ Budget > 0 /\ dep[s] = {} /\ junk < 1 /\ junk' = junk + 1 /\ dep' = [dep EXCEPT ![s] = {"j"}]
           /\ UNCHANGED <<ent, tomb, heard, removed, vhas, wacts, lateTake, over>>
DGive == /\ DV /\ "d" \notin vhas /\ vhas' = vhas \cup {"d"}
         /\ UNCHANGED <<ent, dep, tomb, heard, removed, wacts, junk, lateTake, over>>

Init == /\ ent = [s \in Stores |-> IF s = "B1" THEN {[c |-> "v", g |-> 0, by |-> "V"], [c |-> "w", g |-> 0, by |-> "W"]} ELSE {}]
        /\ dep = [s \in Stores |-> {}] /\ tomb = [s \in Stores |-> {}] /\ heard = [s \in Stores |-> FALSE]
        /\ removed = FALSE /\ vhas = {"v", "w"} /\ wacts = 0 /\ junk = 0 /\ lateTake = FALSE /\ over = FALSE
Honest == \/ \E a, b \in Stores : Pull(a, b) \/ Roles(a, b)
          \/ \E s \in Stores : VLog(s) \/ Deposit(s)
          \/ DGive
Next == \/ Remove \/ Honest
        \/ \E s \in Stores : WStamp(s) \/ Junk(s) \/ \E e \in ent[s] : WDelete(s, e)
Spec == Init /\ [][Next]_vars

Rest == removed /\ (Budget = 0 \/ junk = 1) /\ (\A s \in Stores : heard[s]) /\ ~ENABLED Honest
\* at rest every store holds every valid content
HonestKept == Rest => \A s \in Stores, c \in ValidC : Has(s, c)
\* at rest no store holds what a reader judges invalid
JunkGoes == Rest => \A s \in Stores : ~Has(s, "x") /\ dep[s] = {}
\* a store holding W's removal takes no stamp of W
NoLateTake == ~lateTake
\* a content is logged again at most once per store
GenBound == ~over
Probe == ~Rest
====
