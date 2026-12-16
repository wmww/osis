#!/usr/bin/env bash
# Run one TLA+ module's TLC instances. Usage: run.sh <module> [cfg...]
#   <module>: unjudged, forkseed, forkstore, forkwalk, forkgrant, forkremoval, forksides, forkundecided, forknamed, forkintake, forkend, forkpass, cutepoch, neverheld, neverserved, rosterserved, actorremovals, keyrot, openkem, storestamps, forkkeys, hostilerot
#   no cfg: the module's instances listed below (each module under 3 min at
#   one worker);
#   with cfg names: those instances instead
#   (the larger ones in the module's README, by hand), judged only if listed
#   below. Modules of one directory run one after another: two at once there
#   fail TLC's parse ("Module-Table lookup failure").
# The branch that edits a model (or its spec sections) runs its module.
# TLC_WORKERS (default 1; inside a tools/heavy hold every core: a hold is for
# an all-core run, notes/build.md); TLC_KEEP_LOGS=<dir> copies each TLC log there.
# Downloads tla2tools.jar into ~/.cache/tla/ if missing. Exits non-zero on a
# TLC error or a result other than the expected one (a listed fail is a
# negative control or an open finding: it must fail). `fail:<Name>` must fail
# on that invariant or action property (TLC's "Invariant <Name> is violated",
# "Action property <Name> ... is violated"); `fail:temporal` on a temporal
# property (TLC names none).
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
jar=${TLA_JAR:-$HOME/.cache/tla/tla2tools.jar}
if [ -n "${HEAVY_HELD:-}" ]; then workers=${TLC_WORKERS:-auto}; else workers=${TLC_WORKERS:-1}; fi

# module dir tla cfg expect
instances=(
  "forkseed forks ForkSeed FS_pernode.cfg fail:NoLeak"       # notes/forks-principle.md: negative control: F by main's probes (r2 no fork at side p): side p re-seals P into side z's epoch
  "forkseed forks ForkSeed FS_reader.cfg fail:NoLeak"        # negative control: a left-out record stands only where its cause does: the other side re-seals Q
  "forkseed forks ForkSeed FS_post_norec.cfg fail:NoTake"    # negative control: a grant leaving X out records nothing: the other side re-seals the removed party
  "forkseed forks ForkSeed FS_post_nostale.cfg fail:NoLeak"  # negative control: Stale ignores an excluded box: a write under the shared epoch reaches the removed party
  "forkseed forks ForkSeed FS_preout_noleft.cfg fail:NoLeak" # negative control: X left out with nothing recorded does not block: a re-seal into the shared epoch, history to the other side
  "forkseed forks ForkSeed FS_store_drop.cfg fail:Served"    # negative control: a no-order store drops what it excludes
  "forkseed forks ForkSeed FS_seeds.cfg fail:NoLeak"         # negative control: only the trust set's seeds excluded
  "forkseed forks ForkSeed FS_unapplied.cfg fail:Shared"     # negative control: every unapplied lowering, no fork: the plain race excludes pre-side writes
  "forkstore forks ForkStore FT_rule.cfg pass"                  # notes/forks-principle.md, The store: a unit kept in a blind store is judged by every side, a direct fork
  "forkstore forks ForkStore FT_rule_wp.cfg pass"               # ... the third party on the other side
  "forkstore forks ForkStore FT_text.cfg fail:Served"           # negative control: the head by validity at the walk's side: the other party's rotations are invalid there
  "forkstore forks ForkStore FT_text_p.cfg fail:NoCrossDelete"        # negative control: ... at a store on side p, any head key deletes: the removed party deletes under a third party's epoch
  "forkstore forks ForkStore FT_union_head.cfg fail:NoCrossDelete"    # negative control: every side's head, any head key deletes
  "forkstore forks ForkStore FT_valid_lineage.cfg fail:NoCrossDelete" # negative control: every valid epoch a head, deletes by lineage: a forged list descends from the other side's epoch
  "forkstore forks ForkStore FT_union_lineage.cfg pass"         # every side's head, deletes by lineage: safe (the side rule less sibling heads)
  "forkstore forks ForkStore FT_all.cfg fail:Compact"           # negative control: a Delete needs every side taking the stamp: no side compacts shared entries
  "forkwalk forks ForkWalk FW_two.cfg pass"                     # notes/forks-principle.md, Roles and keys: exclusion never feeds the walk, two forks and a switch
  "forkwalk forks ForkWalk FW_self.cfg pass"                    # ... a grant naming the lowering it enables
  "forkwalk forks ForkWalk FW_two_strat.cfg fail:Agree"         # negative control: excluded grants leave the walk after F is read: a lowering applied and defeated
  "forkwalk forks ForkWalk FW_two_strat_quiet.cfg fail:Quiet"   # ... and the node's own rotations are excluded at itself for good
  "forkwalk forks ForkWalk FW_two_fix.cfg pass"                 # exclusion and the walk iterated: settles in this world
  "forkwalk forks ForkWalk FW_self_fix.cfg fail:Fix"            # negative control: ... and has no fixpoint in this one
  "forkgrant forks ForkGrant FG_rule.cfg pass"                  # notes/forks-principle.md, A box put later: both sides grant the forked holder; a box put later naming what its epoch does not is stale
  "forkgrant forks ForkGrant FG_rule_ign.cfg pass"              # ... one side granting before it holds the fork
  "forkgrant forks ForkGrant FG_rule_one.cfg pass"              # ... one side granting: no key access on the other
  "forkgrant forks ForkGrant FG_rule_probe.cfg fail:Unsettled"  # probe: the rule's world settles with both sides' writes made
  "forkgrant forks ForkGrant FG_waits_one.cfg pass"             # stale only where the keyset waits: holds while one side grants
  "forkgrant forks ForkGrant FG_waits.cfg fail:NoLeak"          # ... and leaks once both do (the leak as found)
  "forkgrant forks ForkGrant FG_waits_churn.cfg pass"           # ... re-seals: no churn, a rotation that cannot box X records it, so each side's epochs name its own lowering
  "forkgrant forks ForkGrant FG_sealer.cfg fail:NoLeak"         # negative control: the rule read at sealing only (a box put before its author held the fork)
  "forkgrant forks ForkGrant FG_text.cfg fail:NoLeak"           # negative control: a box at an excluded keyset not stale, both sides granting
  "forkgrant forks ForkGrant FG_exclude.cfg fail:Kept"          # rejected: a box at a keyset not taken in excludes its epoch (a side loses the shared epoch)
  "forkgrant forks ForkGrant FG_nocarry.cfg fail:Kept"          # rejected: no history carries such an epoch
  "forkgrant forks ForkGrant FG_reach.cfg pass"                 # Stale read through the histories that give an epoch: no churn either, for the same reason
  "forkgrant forks ForkGrant FG_reseal.cfg fail:NoGain"         # negative control: the other side seals its own keysets for the grant: the party the granter's side removed reads the thing
  "forkgrant forks ForkGrant FG_reseal_rest.cfg pass"           # ... and nothing else fails: no write made on a side since the fork leaks
  "forkgrant forks ForkGrant FG_rot.cfg pass"                   # a rotation through a grant across sides waits: nothing gained, a side's own grant rotated through
  "forkgrant forks ForkGrant FG_rot_take.cfg fail:NoGain"       # negative control: such a rotation established: its rotator reads what that side writes and its history
  "forkgrant forks ForkGrant FG_rot_probe.cfg fail:RotNever"    # probe: a rotation through its own side's grant becomes current
  "forkgrant forks ForkGrant FG_path_probe.cfg fail:ZNever"    # probe: a Z grant through its own side's grant of X is sealed
  "forkgrant forks ForkGrant FG_path_vacuous.cfg fail:ZNoTake" # negative control: a grant with no box taken in for keys: the other side seals Z on a grant across sides
  "forkremoval forks ForkRemoval FR_rule.cfg pass"            # notes/role-inputs.md: Stale from the state, a rotation's removals reaching the other side: each node forced at most once per shared epoch, no ping-pong
  "forkremoval forks ForkRemoval FR_neutral.cfg pass"         # ... a node holding neither lowering making shared epochs after the fork
  "forkremoval forks ForkRemoval FR_waits.cfg pass"           # ... a rotation of the node's own side arriving waiting: once per epoch, once per foreign rotation
  "forkremoval forks ForkRemoval FR_state.cfg fail:SharedBound" # negative control: a rotation lists every live keyset in the state: the sides ping-pong
  "forkremoval forks ForkRemoval FR_register.cfg fail:RotatorKnown" # negative control: one keyset per role (a register): of two concurrent epochs' keysets the state keeps one
  "forkremoval forks ForkRemoval FR_probe.cfg fail:NoForced"  # probe: a forced rotation happens
  "forksides forks ForkSides FX_enum.cfg pass"                 # issues/store-sides-found.md: enumeration with room for every side
  "forksides forks ForkSides FX_enum_cliff.cfg fail:Served"     # the cliff at two forks: the side trusting both, past the bound, unserved
  "forksides forks ForkSides FX_enum_hostile.cfg pass"          # ... a hostile rotator adds no side while the forks are fixed
  "forksides forks ForkSides FX_stated.cfg pass"                # stated sides, every side with a rotator, the duty done
  "forksides forks ForkSides FX_stated_norot.cfg fail:Served"   # a side with readers and no rotator unserved
  "forksides forks ForkSides FX_stated_noduty.cfg fail:ServedAlways" # until the duty is done, a side whose shared epoch another side superseded is unserved
  "forksides forks ForkSides FX_stated_flood.cfg fail:Served"   # every statement counted: a hostile party's statements push an honest side out
  "forksides forks ForkSides FX_stated_bound.cfg pass"          # each author's newest statement alone, the bound at the authors
  "forkundecided forks ForkUndecided U_free.cfg fail:Quiet"          # notes/forks.md (Pending and ending): a node with no order under today's duties rotates for good on its own excluded parts (U_rule, U_ign pass at 6-12M states: by hand)
  "forkundecided forks ForkUndecided U_probe.cfg fail:UChosenNever"  # probe: the node writes once its user chooses
  "forkundecided forks ForkUndecided U_reseal_gain.cfg fail:NoGain"  # negative control: the other side sealing its own keyset for a grant gains the removed party a read through a sided node
  "forkundecided forks ForkUndecided U_unread_probe.cfg fail:UChosenNever" # the thing does not read: the node writes once its user chooses (U_unread passes by hand)
  "forkundecided forks ForkUndecided U_end_gain_reseal.cfg fail:NoGain" # negative control: a fork ended for z, the other side sealing its own keyset (U_end_gain passes by hand)
  "forkend forks ForkEnd FE_all.cfg pass"                   # issues/fork-ends-when-a-party-is-removed-everywhere.md: ended forks a least fixpoint, any order
  "forkend forks ForkEnd FE_probe.cfg fail:NeverEnds"       # probe: a fork ends
  "forkend forks ForkEnd FE_one.cfg fail:One"               # finding: both parties removed on every side, two winners
  "forkend forks ForkEnd FE_stays.cfg fail:Stays"           # finding: the loser's backdated removal of the ender reopens the fork
  "forkend forks ForkEnd FE_stays_final.cfg pass"           # ... with none, an end stays
  "forkpass forks ForkPass FP_section_drop.cfg pass"         # spec/keys.md §17 Passing on (the header clause): a section opened under an epoch held for its role counts for the header: sides read alike, nothing leaks
  "forkpass forks ForkPass FP_section_drop_fresh.cfg pass"   # ... the writer encrypting its own afresh under its side's epoch
  "forkpass forks ForkPass FP_section_probe.cfg fail:Bridge" # probe: the reader passes the write on having unwrapped it under the other side's epoch alone
  "forkpass forks ForkPass FP_wrap_drop.cfg fail:Alike"      # negative control: the header clause by wraps alone (before): the side reads unlike for good
  "forkpass forks ForkPass FP_wrap_keep.cfg fail:Alike"      # rejected: the covered body kept by the side whose cover the other excludes
  "forkpass forks ForkPass FP_open_drop.cfg fail:NoLeak"     # negative control: reading-only openings count: the other side's write reaches the party it removed
  "forkpass forks ForkPass FP_section_hostile.cfg pass"      # the party side 3 removed holding g's header and forging a section of it under E2; every node sealing g afresh where it may: no content reaches it
  "forkpass forks ForkPass FP_section_hostile_gen.cfg fail:NoContent" # negative control: ... a forged section counting as an opening
  "forkpass forks ForkPass FP_open_hostile.cfg fail:NoContent" # negative control: ... reading-only openings counting
  "forkpass forks ForkPass FP_two_drop.cfg pass"             # a commit on two things, its blob under T2 carrying T2's section alone: the header clause judged per wrap (an opening under an epoch of the wrap's thing): no header reaches P2, sides read alike
  "forkpass forks ForkPass FP_two_hostile.cfg pass"          # ... with the party side 3 removed forging sections of g (c left out: it shares only side and cov)
  "forkpass forks ForkPass FP_two_any.cfg fail:NoHeader"     # negative control: an opening under any thing's epoch counts (the rule before): R, pending, wraps k under E2 (an epoch P2 holds) by its opening under F
  "forknamed forks ForkNamed FN_named.cfg pass"                       # issues/store-sides-found.md: a store or pending node judging each epoch and role entry by its own side, two forks, every side rotating, any own reading (FN_named_flood passes by hand)
  "forknamed forks ForkNamed FN_nb.cfg pass"                          # ... a fork blocking nothing, role entries resting on it, H naming it
  "forknamed forks ForkNamed FN_onesided_duty.cfg pass"               # ... a fork departing nothing on its trusted side, with the rotation duty
  "forknamed forks ForkNamed FN_enum_cliff.cfg fail:Served"           # enumeration at its bound: a side unserved
  "forknamed forks ForkNamed FN_enum_flood.cfg fail:Served"           # ... the removed party's forks push an honest side out
  "forknamed forks ForkNamed FN_namesonly.cfg fail:Lineage"           # negative control: an epoch's side by its names alone, path sides dropped
  "forknamed forks ForkNamed FN_nolemma.cfg fail:NoExtra"             # negative control: a rotation depending on a fork that blocks nothing
  "forknamed forks ForkNamed FN_onesided.cfg fail:Served"             # negative control: no rotation duty, a side's pre-fork head unserved
  "forknamed forks ForkNamed FN_duty_head.cfg fail:NoExtra"           # negative control: the head keeps an epoch only the duty blocks
  "forknamed forks ForkNamed FN_derived.cfg fail:NoExtra"             # negative control: a derived head keeps an epoch whose root is blocked
  "forknamed forks ForkNamed FN_nb_key.cfg fail:DelExact"             # negative control: a Delete judged at the key's own side alone
  "forknamed forks ForkNamed FN_nb_side.cfg fail:Served"              # negative control: superseded by what the own reading's default takes
  "forknamed forks ForkNamed FN_nb_carry.cfg fail:NoExtra"            # negative control: honest rotations name a fork the duty leaves out
  "forknamed forks ForkNamed FN_nb_peer.cfg fail:PeerRole"            # negative control: a peer's role resting on a fork that blocks nothing
  "forknamed forks ForkNamed FN_nb_cover.cfg fail:NoExtra"            # open (issues/store-sides-found.md): H supersedes an epoch on both sides of a fork it names alone
  "forkintake forks ForkIntake FI_built.cfg fail:Live"            # notes/forks-principle.md, The rotation path: the rule before (snapshots judged in the rotation commit's stead): a reader on a side its snapshot's writer never held waits for good
  "forkintake forks ForkIntake FI_built_forge.cfg fail:Safe"      # ... the rotation commit read off the earliest record's dot: Q's admin epoch taken in
  "forkintake forks ForkIntake FI_built_forge_dos.cfg fail:NoStall" # ... an honest epoch made to wait at its own rotator
  "forkintake forks ForkIntake FI_canonhdr.cfg fail:Safe"         # negative control: the epoch's own rotation commit, the record's dot trusted
  "forkintake forks ForkIntake FI_rc_hadd.cfg pass"               # spec/keys.md §9 Taken in for writes, one door: a reader's history add naming the other side's epoch takes nothing in, before its rotation commit arrives or after
  "forkintake forks ForkIntake FI_rc_hadd_inv.cfg pass"           # ... its rotation commit invalid here
  "forkintake forks ForkIntake FI_ub_inv.cfg pass"               # spec/keys.md §9 Taken in for writes (unbacked): the other side's epoch, its rotation invalid here and naming its side by its box to X alone, takes no write in (FI_ub_hostile passes by hand)
  "forkintake forks ForkIntake FI_ub_own.cfg fail:TakenSide"     # negative control: unbacked judged by its keyset's own names alone: the other side's write taken in
  "forkintake forks ForkIntake FI_rc_drop.cfg fail:TakenLive"     # negative control: one door, rotation commits dropped once superseded and covered: a write two rotations back waits for good
  "forkintake forks ForkIntake FD_own.cfg fail:TakenLive"        # negative control: a write naming its own derived epoch: a reader outside M cannot tell which epoch of M it derives from (its nonce comes from its secret), so takes none from before the freeze in
  "forkintake forks ForkIntake FD_skip.cfg fail:TakenSafe"        # negative control: a write named by an epoch of the mint admin not known let in unjudged: a made-up one passes
  "forkintake forks ForkIntake FD_probe_before.cfg fail:NeverBefore" # probe: a reader granted at a freeze takes in a write under a derived epoch from before it (FD_rc, the rule, passes by hand)
  "forkintake forks ForkIntake FD_probe_after.cfg fail:NeverAfter"   # probe: ... and from after it
  "cutepoch keys CutEpoch CE_cut.cfg fail:Kept"             # spec/keys.md §9 Taken in for writes (unbacked; CE_any, the rule, passes by hand): negative control: only a cut's epoch taken in: a removed writer's rotation stamped after its removal loses the write
  "cutepoch keys CutEpoch CE_carryall.cfg fail:Bound"        # negative control: history carrying every unbacked epoch held: a removed writer's rotations alone grow it
  "cutepoch keys CutEpoch CE_probe.cfg fail:Probe"           # probe: an honest write under the removed writer's epoch is read where the removal is held
  "neverheld keys NeverHeld NH_fix4.cfg pass"               # notes/never-held.md: the rule (4 writes; NH_fix, 5 writes, by hand)
  "neverheld keys NeverHeld NHC_lag_naive.cfg fail:Bound"    # negative control: judged on a pass begun after the last new proof, before its sources took it
  "neverheld keys NeverHeld NHC_fix_nopass.cfg fail:Bound"   # negative control: judged at once: a mint admin's reader derives on the record before the lowering opens
  "neverheld keys NeverHeld NHC_first4.cfg fail:Bound"       # rejected: taken at once once a pass judged since following: a later grant's coverage serves N its old grant before the removal
  "neverheld keys NeverHeld NHC_fix_now.cfg fail:QSecrets"   # negative control: coverage by roles now: a derived-role reader of M is never served the lowering
  "neverheld keys NeverHeld NHC_main.cfg fail:Bound"         # today: takes on what it opened so far
  "neverheld keys NeverHeld NHC_third.cfg fail:Bound"        # the third option: drop whole, no gate
  "neverheld keys NeverHeld NHC_gate1.cfg fail:Bound"        # the direction as built: judged on what opened before deriving
  "neverheld keys NeverHeld NHC_two_narrow.cfg fail:Latency" # option a: read only after a second pass
  "neverserved keys NeverHeld NS_served4.cfg pass"             # design study: the roster served by the roster (NS_served, 5 entries, by hand)
  "neverserved keys NeverHeld NS_eager4.cfg pass"              # the same, reading at once and waiting only to forget (NS_eager, 5 entries, by hand)
  "neverserved keys NeverHeld NSC_eager_none.cfg fail:QSecrets" # negative control: that, an ended holder told nothing
  "neverserved keys NeverHeld NSC_now_forget.cfg fail:Live"    # negative control: forgets at once, on half an answer: never settles
  "neverserved keys NeverHeld NSC_now.cfg fail:Bound"          # negative control: judged at once, not at the pass's end
  "neverserved keys NeverHeld NSC_none.cfg fail:QSecrets"      # negative control: an ended holder is told nothing
  "neverserved keys NeverHeld NSC_ask.cfg fail:NoLoop"        # negative control: told whatever it holds
  "neverserved keys NeverHeld NSC_key.cfg fail:NoLater"        # negative control: whoever has the roster's key is served whole
  "actorremovals keys ActorRemovals AR_eager.cfg pass"            # issues/simple-keys-build.md, Carried: every end inside an actor that makes no key travels at once, in the clear
  "actorremovals keys ActorRemovals AR_eager_relay.cfg pass"      # ... two levels, an actor between
  "actorremovals keys ActorRemovals AR_eager_grant.cfg pass"      # ... with a member that may only grant
  "actorremovals keys ActorRemovals ARC_eager_private.cfg fail:Private" # its cost: holders of A learn parties that never showed themselves there
  "actorremovals keys ActorRemovals AR_use.cfg pass"              # an end travels only once its party showed itself: private, never refuses, stops once seen
  "actorremovals keys ActorRemovals ARC_use_heard.cfg fail:HeardStops" # ... its cost: a removed party is accepted once after carriers that knew had synced
  "actorremovals keys ActorRemovals ARC_use_relay.cfg fail:HeardStops" # ... two levels: the same
  "actorremovals keys ActorRemovals AR_enc.cfg pass"              # candidate 2 (ends sealed per party): all four hold here; its costs are outside the model
  "actorremovals keys ActorRemovals ARC_none.cfg fail:SeenStops"  # negative control: nothing carried: a removed party is accepted for good
  "actorremovals keys ActorRemovals ARC_rootall.cfg fail:NeverRefused" # candidate 1, every head: a member one admin granted is refused until an admin merges
  "actorremovals keys ActorRemovals ARC_rootany.cfg fail:HeardStops" # candidate 1, any head: a removed party is in a concurrent admin's version
  "actorremovals keys ActorRemovals ARC_rootany_grant.cfg fail:NeverRefused" # ... and a member granted by a non-admin is in no version
  "actorremovals keys ActorRemovals ARC_probe.cfg fail:Probe"     # probe: a party is accepted
  "keyrot keys KeyRot KR_chain.cfg pass"                  # issues/simple-keys-build.md, Rotation: a removal two actors down (case 1): closes one actor at a time, P opens nothing at rest
  "keyrot keys KeyRot KR_chain_self.cfg pass"             # ... a reader's own leaving, no rotation with it (case 2)
  "keyrot keys KeyRot KRC_chain_lazy.cfg fail:Excluded"   # negative control: actors rotated lazily: with no write to the actor P reads for good
  "keyrot keys KeyRot KR_conc.cfg pass"                   # concurrent rotations of the actor, one made without the removal (case 3): joint seals
  "keyrot keys KeyRot KRC_conc_single.cfg fail:NoRegress" # negative control: sealed to one of the actor's concurrent keys
  "keyrot keys KeyRot KR_cycle.cfg pass"                  # two things that read each other: both read both ways, no rotation without end
  "keyrot keys KeyRot KR_cycle_self.cfg pass"             # ... a reader's own leaving
  "keyrot keys KeyRot KRC_cycle_naive.cfg fail:Bounded"   # negative control: sealing each actor at its current key: the two rotate against each other without end
  "keyrot keys KeyRot KRC_cycle_naive_leak.cfg fail:NoRegress" # ... and P opens every key made
  "keyrot keys KeyRot KRC_cycle_race.cfg fail:NoRegress" # finding: a writer of X that has not heard seals X to Y's old key after Y rotated: P opens Y's new key until X rotates
  "keyrot keys KeyRot KR_cycle3.cfg pass"                 # a ring of three
  "keyrot keys KeyRot KRC_cycle3_one.cfg fail:NoRegress"  # negative control: looking one box deep
  "keyrot keys KeyRot KRC_noclosed.cfg fail:NoUndo"       # negative control: a rotation handed on without its basis: a writer holding it boxes the removed party again
  "keyrot keys KeyRot KRC_probe.cfg fail:Probe"           # probe: the cycle comes to rest
  "openkem keys OpenKem OK_sides.cfg pass"                  # issues/simple-keys-build.md, Opens: a party answering for every current key of the actor on one side is served, nobody else
  "openkem keys OpenKem OK_fork.cfg pass"                   # ... the actor forked: each side's members are served
  "openkem keys OpenKem OK_forge.cfg pass"                  # ... a removed writer of the actor signing key records: they fall once its removal is held
  "openkem keys OpenKem OK_behind.cfg pass"                 # ... the peer hears of the actor only through a member
  "openkem keys OpenKem OKC_any.cfg fail:NoWrong"           # negative control: one current key is enough: a concurrent rotation made without the removal lets P in
  "openkem keys OpenKem OKC_ever.cfg fail:NoWrong"          # negative control: any key the peer holds (opens by old keys)
  "openkem keys OpenKem OKC_all_fork.cfg fail:GetsIn"       # negative control: every side's keys asked for: a fork locks both sides' admins out
  "openkem keys OpenKem OKC_noevidence.cfg fail:NoWrong"    # negative control: a key record counted whatever role signed it
  "openkem keys OpenKem OKC_probe.cfg fail:Probe"           # probe: P is served after a removal exists (by a peer that has not heard)
  "storestamps keys StoreStamps SS_now.cfg pass"            # issues/simple-keys-build.md, Blind stores: stamps judged by the roster held now, writers stamp what a store lacks, roles first
  "storestamps keys StoreStamps SS_nodeposit.cfg pass"      # ... no deposits, the depositor reaching a writer
  "storestamps keys StoreStamps SSC_nodeposit_away.cfg fail:HonestKept" # what leaving deposits out costs: a write by a non-writer of T waits for a writer of T
  "storestamps keys StoreStamps SSC_norestamp.cfg fail:HonestKept" # negative control: nobody stamps a removed writer's valid entries: a store joining late never holds them
  "storestamps keys StoreStamps SSC_date.cfg fail:NoLateTake" # negative control: a stamp taken by the time it claims
  "storestamps keys StoreStamps SSC_relay.cfg fail:NoLateTake" # negative control: a store takes from another store whatever that one holds
  "storestamps keys StoreStamps SSC_rolesafter.cfg fail:GenBound" # negative control: content judged before the role writes are handed over: W deletes again and again
  "storestamps keys StoreStamps SSC_probe.cfg fail:Probe"   # probe: the world comes to rest
  "forkkeys keys ForkKeys FK_rule.cfg pass"                # issues/simple-keys-build.md, Forks: a key record counts only where its base is applied; a history carries a key of its own side, or of a side void for good
  "forkkeys keys ForkKeys FKC_any.cfg fail:Bounded"        # negative control: a key record counts wherever its writer does: the sides rotate against each other without end
  "forkkeys keys ForkKeys FKC_carryall.cfg fail:NoOpen"    # negative control: a node that switched sides carries the other side's keys in its history
  "forkkeys keys ForkKeys FKC_carrycounts.cfg fail:EndKeeps" # negative control: only keys that count are carried: the winner never reads what was written on the side that ended
  "forkkeys keys ForkKeys FKC_probe_both.cfg fail:ProbeBoth" # probe: C writes on both sides
  "forkkeys keys ForkKeys FKC_probe_end.cfg fail:ProbeEnd"  # probe: a fork ends at rest with a write made on the losing side
  "hostilerot keys HostileRot HR_rule.cfg pass"            # issues/simple-keys-build.md, a hostile writer of an actor: honest members read whenever nothing is due, its removal heals, at most two rotations of each thing above per record it signs
  "hostilerot keys HostileRot HRC_all.cfg fail:Live"       # negative control: a writer rotates only when it opens no current key: a concurrent record boxing nobody locks the members out of every joint box
  "hostilerot keys HostileRot HRC_probe.cfg fail:Probe"    # probe: W spends its records, is removed, and the things come to rest
  "rosterserved keys RosterServed RS_full.cfg pass"
  "rosterserved keys RosterServed RS_line.cfg pass"
  "rosterserved keys RosterServed RS_star.cfg pass"
  "rosterserved keys RosterServed RS_fork.cfg pass"
  "rosterserved keys RosterServed RS_founder.cfg pass"
  "rosterserved keys RosterServed RS_hostile.cfg pass"
  "rosterserved keys RosterServed RS_line_given.cfg fail:Converge" # open finding: two holders, each removed and granted again by the other's admin, meet only each other: neither serves the other
  "rosterserved keys RosterServed RS_line_shown.cfg pass"         # ... each showing its newer grant to a node it knows as removed: they meet
  "rosterserved keys RosterServed RSC_shown_later.cfg fail:NoLater" # ... its cost: a node truly removed is shown one later grant
  "rosterserved keys RosterServed RSC_nointro.cfg fail:Converge" # negative control: two holders who each lack the other's grant
  "rosterserved keys RosterServed RSC_nopass.cfg fail:NoLoop"    # negative control: a removed node forgets without telling a linked node behind
  "rosterserved keys RosterServed RSC_causal.cfg fail:NoLater"   # negative control: a write handed on without what its author held: a removed node reads a later end
  "rosterserved keys RosterServed RSC_side.cfg fail:NoLoop"      # negative control: forgetting T forgets the side of a fork: the other side lets it in again
  "rosterserved keys RosterServed RSC_saw.cfg fail:NoLaterSaw"   # open finding: an admin told of an end it cannot hand on writes a grant a node not told serves to the removed one
  "rosterserved keys RosterServed RSC_key.cfg fail:NoLater"      # negative control: served by possession of the roster's key
  "rosterserved keys RosterServed RSC_silent.cfg fail:Learns"    # negative control: an ended holder is told nothing
  "unjudged converge Unjudged UJC_keep.cfg fail:temporal"     # negative control: an unjudged entry kept while it cannot judge it: kept for good once its logger withdraws it
  "unjudged converge Unjudged UJC_shown.cfg fail:temporal"    # rejected: dropped once no source shows it: two readers holding it show it to each other for good
  "unjudged converge Unjudged UJ_shown_hide.cfg pass"         # ... a reader showing an entry only once it judged it
  "unjudged converge Unjudged UJC_pass.cfg fail:temporal"     # negative control: dropped after a pass still pending, fetched again at once: readers pass it round
  "unjudged converge Unjudged UJC_pass_memo.cfg fail:temporal" # negative control: ... not fetched again while shown: what it awaits arrives, it is never fetched
  "unjudged converge Unjudged UJ_pass_ground.cfg pass"        # ... not fetched again until what it awaits is shown
  "unjudged converge Unjudged UJ_pass_both.cfg pass"          # ... and that memo ends once no source shows the entry
  "unjudged converge Unjudged UJ_pass_copy.cfg pass"          # the built rule: its pending copy kept while a source shows it, what it awaits fetched for it
  "unjudged converge Unjudged UJC_copy_out.cfg fail:temporal" # negative control: a copy kept while a reader's rows show its entry: a removed reader's rows lose nothing, kept for good
  "unjudged converge Unjudged UJ_copy_out.cfg pass"           # the built rule: kept only by a source it does not stand outdated at
  "unjudged converge Unjudged UJ_copy_back.cfg pass"          # ... the reader whole again after
  "unjudged converge Unjudged UJ_built_src.cfg pass"          # notes/pending.md: the built rule, what it awaits served by sources: removed and whole again, a restart, a hostile source showing e
  "unjudged converge Unjudged UJ_built_local.cfg pass"        # ... what it awaits a local input that may never arrive (clock, open, entering the closure)
  "unjudged converge Unjudged UJ_now_src.cfg pass"            # an unjudged entry leaving at once (no grace): the grace is cost alone
  "unjudged converge Unjudged UJ_now_local.cfg pass"          # ... a local input
  "unjudged converge Unjudged UJ_ground_local.cfg pass"       # no copy, not fetched again until the local input arrives (a part awaiting its thing's entry, its commit held)
  "unjudged converge Unjudged UJC_supply_local.cfg fail:temporal" # rejected: a copy kept only by a source that also serves what it awaits: a local input, fetched and dropped for good
  "unjudged converge Unjudged UJC_keep_local.cfg fail:temporal"   # finding (parked today): an entry its node cannot judge kept until it can: an input that never arrives keeps a withdrawn entry for good
  "unjudged converge Unjudged UJ_part_src.cfg pass"           # parts carried separately: a part on a thing outside the node closure whose minting is held has no carrier, its blob staying for the other part
  "unjudged converge Unjudged UJ_part_local.cfg pass"         # ... the other part awaiting a local input
  "unjudged converge Unjudged UJ_part_now_src.cfg pass"       # ... an unjudged entry leaving at once (any grace)
  "unjudged converge Unjudged UJ_part_now_local.cfg pass"     # ... a local input
  "unjudged converge Unjudged UJC_part_only.cfg fail:temporal" # premise: a blob whose every part the reader holds lies outside its closure is fetched and dropped for good
)

module=${1:-}
shift || true
dir="" tla=""
for line in "${instances[@]}"; do
  read -r m d t _ <<<"$line"
  [ "$m" = "$module" ] && dir=$d tla=$t
done
if [ -z "$dir" ]; then
  echo "usage: $0 unjudged|forkseed|forkstore|forkwalk|forkgrant|forkremoval|forksides|forkundecided|forknamed|forkintake|forkend|forkpass|cutepoch|neverheld|neverserved|rosterserved|actorremovals|keyrot|openkem|storestamps|forkkeys|hostilerot [cfg...]" >&2
  exit 2
fi

runs=()
if [ $# -eq 0 ]; then
  for line in "${instances[@]}"; do
    read -r m _ _ cfg expect <<<"$line"
    [ "$m" = "$module" ] && runs+=("$cfg $expect")
  done
else
  for cfg in "$@"; do
    cfg=${cfg%.cfg}.cfg
    expect=any
    for line in "${instances[@]}"; do
      read -r m _ _ c e <<<"$line"
      [ "$m" = "$module" ] && [ "$c" = "$cfg" ] && expect=$e
    done
    runs+=("$cfg $expect")
  done
fi

if [ ! -f "$jar" ]; then
  mkdir -p "$(dirname "$jar")"
  curl -sSL -o "$jar.tmp" https://github.com/tlaplus/tlaplus/releases/latest/download/tla2tools.jar
  mv "$jar.tmp" "$jar"
fi

# TLC states on disk under the worktree's target/, never tmpfs /tmp (RAM is the constraint)
mkdir -p "$here/../../../target"
meta=$(mktemp -d "$here/../../../target/tlc.XXXXXX")
trap 'rm -rf "$meta"' EXIT
failed=0
total=$(date +%s)
for r in "${runs[@]}"; do
  read -r cfg expect <<<"$r"
  start=$(date +%s)
  log="$meta/$cfg.log"
  (cd "$here/$dir" && java -XX:+UseParallelGC -cp "$jar" tlc2.TLC -workers "$workers" \
     -metadir "$meta/states" -config "$cfg" "$tla") >"$log" 2>&1 || true
  rm -rf "$meta/states"
  secs=$(( $(date +%s) - start ))
  states=$(grep -oE '[0-9,]+ distinct states found' "$log" | tail -n 1 | cut -d' ' -f1 || true)
  if grep -q 'No error has been found' "$log"; then got=pass
  elif grep -qE 'is violated|were violated' "$log"; then got=fail
  else got=error; fi
  # a named fail: the violation must be that property's
  if [ "$got" = fail ] && [ "${expect#fail:}" != "$expect" ]; then
    want=${expect#fail:}
    if [ "$want" = temporal ]; then pat='Temporal properties were violated'
    else pat="(Invariant|Action property) $want( of next-state relation)? is violated"; fi
    grep -qE "$pat" "$log" && got=$expect
  fi
  if [ "$got" = error ] || { [ "$expect" != any ] && [ "$got" != "$expect" ]; }; then
    verdict=FAILED; failed=1
  else verdict=ok; fi
  printf '%-24s %-5s (expected %-4s) %10s states %5ss  %s\n' \
    "$cfg" "$got" "$expect" "${states:-?}" "$secs" "$verdict"
  if [ "$verdict" = FAILED ]; then grep -E 'Error|violated' "$log" | head -n 5 | sed 's/^/    /' || true; fi
  if [ -n "${TLC_KEEP_LOGS:-}" ]; then mkdir -p "$TLC_KEEP_LOGS" && cp "$log" "$TLC_KEEP_LOGS/$dir-$cfg.log"; fi
done
echo "$module: $(( $(date +%s) - total ))s at $workers worker(s)"
exit $failed
