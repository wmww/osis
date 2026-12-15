#!/usr/bin/env bash
# Run one TLA+ module's TLC instances. Usage: run.sh <module> [cfg...]
#   <module>: converge, incarnation, routes, unjudged, forkseed, forkstore, forkwalk, forkgrant, forkremoval, forksides, forkundecided, forknamed, forkintake, forkend, forkpass, cutepoch, neverheld, neverserved, rosterserved, netstream1, netstream2, netstream3, netstream4, netshared, opensrestore, openswants
#   no cfg: the module's instances listed below (each module under 3 min at
#   one worker, but netstream1-4: the stream model's instances in four parts,
#   each one tools/heavy hold, S_restore alone in the first at about 550 s);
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
  "rosterserved keys RosterServed RS_full.cfg pass"
  "rosterserved keys RosterServed RS_line.cfg pass"
  "rosterserved keys RosterServed RS_star.cfg pass"
  "rosterserved keys RosterServed RS_fork.cfg pass"
  "rosterserved keys RosterServed RS_founder.cfg pass"
  "rosterserved keys RosterServed RS_hostile.cfg pass"
  "rosterserved keys RosterServed RS_line_given.cfg fail:Converge" # open finding: two holders, each removed and granted again by the other's admin, meet only each other: neither serves the other
  "rosterserved keys RosterServed RSC_nointro.cfg fail:Converge" # negative control: two holders who each lack the other's grant
  "rosterserved keys RosterServed RSC_nopass.cfg fail:NoLoop"    # negative control: a removed node forgets without telling a linked node behind
  "rosterserved keys RosterServed RSC_causal.cfg fail:NoLater"   # negative control: a write handed on without what its author held: a removed node reads a later end
  "rosterserved keys RosterServed RSC_side.cfg fail:NoLoop"      # negative control: forgetting T forgets the side of a fork: the other side lets it in again
  "rosterserved keys RosterServed RSC_saw.cfg fail:NoLaterSaw"   # open finding: an admin told of an end it cannot hand on writes a grant a node not told serves to the removed one
  "rosterserved keys RosterServed RSC_key.cfg fail:NoLater"      # negative control: served by possession of the roster's key
  "rosterserved keys RosterServed RSC_silent.cfg fail:Learns"    # negative control: an ended holder is told nothing
  "converge converge Converge CV_flip.cfg pass"            # re-judgement over standing offers (notes/convergence-design.md): a validity flip, the voider held whole
  "converge converge Converge CV_cover.cfg pass"           # ... a cover that stops covering (a purged replacer): fetched back from a holder
  "converge converge Converge CVC_declined.cfg fail:temporal" # today: no row for an entry declined on arrival, never fetched once valid
  "converge converge Converge CVC_letgo.cfg fail:temporal"    # negative control: a role commit let go as giving nothing is forgotten, never fetched once it gives
  "converge converge Converge CVC_record.cfg fail:temporal"   # today: a drop under a cover stays while the cover is held, purged replacer or not
  "converge converge Converge CVC_relog.cfg fail:temporal"    # adversary: logging again bounded, a Delete on stale inputs: the deleter turns take with no row and no route
  "converge converge Converge CVC_relog_first.cfg fail:temporal" # ... even with every input a Delete reads first at the source: the holder spent its logging before the input reached it
  "converge converge Converge CV_relog_ground.cfg pass"       # ... with that, and any input moving at the holder a change of ground
  "converge converge Converge CVC_relog_groundonly.cfg fail:temporal" # ... the ground rule without inputs first
  "incarnation converge Incarnation IN_record.cfg pass"          # incarnation rule: an acknowledged statement counts only against the record incarnation it was taken under; a restore with no cursor in play states again; a restart never does (Cheap)
  "incarnation converge Incarnation INC_record.cfg fail:temporal" # today: detection by cursor alone, none in play: the lost statement is never sent again
  "incarnation converge Incarnation INC_counter.cfg fail:temporal" # negative control: a plain record write counter: a write after the restore reaches the lost position
  "incarnation converge Incarnation IN_unit.cfg pass"            # a source that drops S and keeps it again: a position of another unit-log incarnation lists from the start
  "incarnation converge Incarnation INC_unit.cfg fail:temporal"  # negative control: resumed from the stored position, the view keeps what the source no longer shows
  "incarnation converge Incarnation IN_class.cfg pass"           # a stub widening to reader: the class is part of what a position counts against
  "incarnation converge Incarnation INC_class.cfg fail:temporal" # negative control: kept position, the entries a stub was not served are never shown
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
  "routes converge Routes RT_loser.cfg pass"                # routes rule: a frontier drop under an epoch the holder lacks, read through the copy at its certificate epoch
  "routes converge Routes RT_winner.cfg pass"               # ... a write making the holder's void grant stand, under an epoch it takes only after
  "routes converge Routes RT_alone.cfg pass"                # ... a removal that went alone, logged under the covering rotation's epoch
  "routes converge Routes RT_grows.cfg pass"                # ... an entry that becomes ending after it was logged
  "routes converge Routes RTC_unread.cfg fail:temporal"     # today: no copy on the unit's own thing
  "routes converge Routes RTC_alone.cfg fail:temporal"      # today: no copy; the removal's body is under an epoch the holder lacks
  "routes converge Routes RTC_newest.cfg fail:temporal"     # negative control: the copy at the newest epoch boxed to the holder, which the winner takes only after
  "routes converge Routes RTC_spent.cfg fail:temporal"      # negative control: a spent credential keyed on the rotations alone: a copy logged after the close never reopens
  "routes converge Routes RTC_grows.cfg fail:temporal"      # negative control: ending judged when logged
  "netstream1 net MCStream S_restore.cfg pass"
  "netstream2 net MCStream S_loss.cfg pass"
  "netstream2 net MCStream S_oneway.cfg pass"
  "netstream2 net MCStream S_live.cfg pass"
  "netstream2 net MCStream S_lostans.cfg pass"     # a server lacking the requester's statement (an answer lost with a drop): the refused join named again settles
  "netstream2 net MCStream SN_lostans.cfg fail:temporal" # negative control: a join refused while l is a member left unjoined
  "netstream3 net MCStream S_join.cfg pass"
  "netstream3 net MCStream SN_inc.cfg fail"
  "netstream3 net MCStream SN_copies.cfg fail"
  "netstream3 net MCStream SN_infer_lit.cfg fail"
  "netstream3 net MCStream SN_infer_knew.cfg fail"
  "netstream3 net MCStream SN_joindur.cfg fail"
  "netstream3 net MCStream SN_cursor.cfg fail"
  "netstream3 net MCStream SN_gate.cfg fail"
  "netstream3 net MCStream SN_bothpull.cfg fail"
  "netstream3 net MCStream SN_rearm.cfg fail"
  "netstream3 net MCStream SN_stmtkept.cfg fail:CaughtUpHolds" # negative control: a close lost with a drop is never stated again
  "netstream3 net MCStream SN_naming.cfg fail:CaughtUpHolds" # finding (issues/record-own-statements.md): a record restored from before its own acknowledged open, the spec as written
  "netstream4 net MCStream S_copies.cfg pass"
  "netstream4 net MCStream SN_leftvoid.cfg fail:PresenceSound" # control: a member that left keeps its position past a reply from the start (LeftVoid off)
  "netstream4 net MCStream SN_history.cfg fail"
  "netstream4 net MCStream SN_listdels.cfg fail"
  "netstream4 net MCStream SN_servehalf.cfg fail"   # negative control: caught up from the pulling half alone (CaughtUpServed)
  "netstream4 net MCStream SN_applied.cfg fail"     # negative control: served to the end counted before the peer's Applied
  "netstream4 net MCStream SN_pres.cfg fail"        # finding: only a trimmed listing replaces presence (the spec as written)
  "netstream4 net MCStream SN_trim.cfg fail"        # negative control: no trimmed reply below the deletion horizon (PresenceSound)
  "netstream4 net MCStream SN_echotold.cfg fail:PresenceSound" # negative control: an applied send counts though the requester took it not and told nothing (PresenceSound)
  "netstream4 net MCStream SN_echocount.cfg fail:PresenceComplete" # negative control: the filter without counting applied sends (PresenceComplete)
  "netstream4 net MCStream SN_echodurable.cfg fail:PresenceComplete" # negative control: the peer's count kept across connections (PresenceComplete)
  "netstream4 net MCStream SN_echoanchor.cfg fail:PresenceSound" # negative control: no anchor, b restored from before it took the entry is counted holding it (PresenceSound)
  "netstream4 net MCStream SN_echocheck.cfg fail:PresenceSound" # negative control: the held anchor replaced before a reply checked it (PresenceSound)
  "netstream4 net MCStream SN_echowait.cfg fail:PresenceSound" # negative control: a waiting anchor carried across connections, its counts taken at once (PresenceSound)
  "netstream4 net MCStream S_reportwin.cfg pass"      # every applied page reports, a listing's too
  "netstream4 net MCStream SN_reportwin.cfg fail:PresenceComplete" # negative control: a listing reports at its end and the server counts its newest page alone (PresenceComplete)
  "netshared net MCShared T_cred.cfg pass"
  "netshared net MCShared T_gain.cfg pass"
  "netshared net MCShared T_remove.cfg pass"
  "netshared net MCShared T_recloss.cfg pass"
  "netshared net MCShared T_copies.cfg pass"
  "netshared net MCShared T_hostile.cfg pass"
  "netshared net MCShared T_until.cfg pass"
  "netshared net MCShared T_follow.cfg pass"
  "netshared net MCShared T_followdrop.cfg pass"
  "netshared net MCShared T_followrem.cfg pass"
  "netshared net MCShared T_live.cfg pass"
  "netshared net MCShared TN_untilack.cfg fail"
  "netshared net MCShared TN_tag.cfg fail"
  "netshared net MCShared TN_until.cfg fail"
  "netshared net MCShared TN_genbase.cfg fail"
  "netshared net MCShared TN_report.cfg fail"
  "netshared net MCShared TN_cursorrep.cfg fail"
  "netshared net MCShared TN_stmtkept.cfg fail:RuleHolds" # negative control: a close lost with a drop is never stated again
  "netshared net MCShared TN_fresh.cfg fail:RuleHolds"    # negative control: a filter arrival's new entries untested
  "netshared net MCShared TN_naming.cfg fail:RuleHolds"   # finding (issues/record-own-statements.md): an acknowledgement lost with a drop, the open stated again, the spec as written
  "opensrestore opens OpensRestore OR_tester.cfg pass"            # spec/sync-opens.md §3: a statement unacknowledged from the step that makes it, a statement made and a Hit accepted counted in the position, a whole filter on a base not held tested whole: the tester's record restored, a connection lost
  "opensrestore opens OpensRestore OR_shower.cfg pass"            # ... the shower's record restored
  "opensrestore opens OpensRestore ORC_unacked.cfg fail:Good"     # negative control: only a verdict that is not the acknowledged one is stated: an answer lost leaves the peer holding the open
  "opensrestore opens OpensRestore ORC_owncount.cfg fail:Good"    # negative control: a statement made moves no position: the tester restored from before one resumes its record
  "opensrestore opens OpensRestore ORC_count.cfg fail:Good"       # negative control: a proof added moves no position: the shower restored from before it, the tester's proof one-sided
  "opensrestore opens OpensRestore ORC_whole.cfg fail:Good"       # negative control: a whole filter tests nothing anew: the tester restored from before an addition never tests its credential
  "opensrestore opens OpensRestore ORC_wholeowes.cfg fail:Good"   # negative control: ... though a side behind its peer's position tests everything again: no position moved
  "opensrestore opens OpensRestore ORC_drop.cfg fail:Stable"      # rejected: a side behind its peer's position restates and the peer drops its statement: a lost answer unshares what was right
  "opensrestore opens OpensRestore ORC_replace.cfg fail:Cheap"    # rejected: ... the peer keeping it until restated: a lost Hit answer restates an open acknowledged and unchanged
  "openswants opens OpensWants OW_pos.cfg pass"                   # spec/sync-opens.md §4 Wanted: a thing wanted no more moves the log's end, and a record told only below it is named the wanted things whole: connections lost, answers read and not written
  "openswants opens OpensWants OWC_none.cfg fail:Good"            # negative control: named wanted no more on the connection up alone: lost with it, or never named while away, the peer keeps the ask
  "openswants opens OpensWants OWC_away.cfg fail:Good"            # negative control: the whole naming owed only for a thing that went with no connection: one named wanted no more on a connection lost keeps its ask
  "openswants opens OpensWants OWC_always.cfg fail:Cheap"         # rejected: every take names the wanted things whole: a reconnect names what the peer acknowledged
)

module=${1:-}
shift || true
dir="" tla=""
for line in "${instances[@]}"; do
  read -r m d t _ <<<"$line"
  [ "$m" = "$module" ] && dir=$d tla=$t
done
if [ -z "$dir" ]; then
  echo "usage: $0 converge|incarnation|routes|unjudged|forkseed|forkstore|forkwalk|forkgrant|forkremoval|forksides|forkundecided|forknamed|forkintake|forkend|forkpass|cutepoch|neverheld|neverserved|rosterserved|netstream1|netstream2|netstream3|netstream4|netshared|opensrestore|openswants [cfg...]" >&2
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
