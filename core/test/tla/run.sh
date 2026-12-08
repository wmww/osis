#!/usr/bin/env bash
# Run one TLA+ module's TLC instances. Usage: run.sh <module> [cfg...]
#   <module>: sync, sides, rotation, reseal, joint, jointrule, depth0, lockout, nohist, finalize, cover, tail, withdrawn, leftout, forkrot, forkdepth, forkcarry, forkfilter, forkseed, forkstore, forkwalk, forkgrant, planted, kemkeys, stepkeys, entry, derive, depjoint, depcarry, freeze, rotboxed, steps, heads, converge, incarnation, routes, netstream, netshared, netopen, netmember, nethold, netkeep
#   no cfg: the module's instances listed below (each module under 3 min at
#   one worker, but depth0: 10-20 min); with cfg names: those instances instead
#   (the larger ones in the module's README, by hand), judged only if listed
#   below. Modules of one directory run one after another: two at once there
#   fail TLC's parse ("Module-Table lookup failure").
# The branch that edits a model (or its spec sections) runs its module.
# TLC_WORKERS (default 1); TLC_KEEP_LOGS=<dir> copies each TLC log there.
# Downloads tla2tools.jar into ~/.cache/tla/ if missing. Exits non-zero on a
# TLC error or a result other than the expected one (a listed fail is a
# negative control or an open finding: it must fail). `fail:<Name>` must fail
# on that invariant or action property (TLC's "Invariant <Name> is violated",
# "Action property <Name> ... is violated"); `fail:temporal` on a temporal
# property (TLC names none).
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
jar=${TLA_JAR:-$HOME/.cache/tla/tla2tools.jar}
workers=${TLC_WORKERS:-1}

# module dir tla cfg expect
instances=(
  "sync sync MC deposit.cfg pass"
  "sync sync MC kept.cfg pass"
  "sync sync MC kept_after.cfg pass"
  "sync sync MC por_live.cfg pass"
  "sides sides MC kill_touch.cfg pass"           # notes/disputes.md, Storage under a fork
  "sides sides MC purge_touch.cfg pass"
  "sides sides MC strong_touch.cfg pass"         # a strong reference, judged after a complete pass
  "sides sides MC strong_nowait.cfg fail"        # negative control: judged at once
  "sides sides MC branch_kill.cfg pass"          # store branching, rule lifted per branch
  "sides sides MC branch_bridge.cfg pass"        # ... members carry clean bodies across
  "sides sides MC concede.cfg pass"              # a concession ends the fork
  "sides sides MC tidy_need.cfg pass"            # the need rule: one-side superseded writes go
  "sides sides MC kill_none.cfg fail"            # negative control: no gate, loss and loop
  "rotation rotation Rotation MC_grant.cfg pass" # liveness
  "rotation rotation Rotation MC_plant.cfg pass"
  "rotation rotation Rotation MC_safety.cfg pass"
  "rotation rotation Rotation MC_reorder.cfg pass"
  "rotation rotation Rotation MC_fork.cfg pass"
  "rotation rotation Rotation MC_c2_boxcovers.cfg fail" # negative control: a box-less holder covered
  "rotation rotation Rotation MC_grant_noclaim.cfg fail:temporal" # negative control: a grant carries no claim: the late grantee never opens S
  "reseal rotation Reseal RS_build.cfg pass"       # another's content encrypted under the node's epoch only while an epoch it opened it under is established (spec/keys.md §17 Passing on)
  "reseal rotation Reseal RS_build_live.cfg pass"  # ... and once W arrives, it is
  "reseal rotation Reseal RS_openedest.cfg pass"   # sealing again under the opened epoch itself is safe too
  "reseal rotation Reseal RS_opened.cfg pass"      # ... established or not
  "reseal rotation Reseal RS_newest.cfg fail"      # negative control: under the sealer's newest current epoch (the leak)
  "reseal rotation Reseal RS_forged.cfg fail"      # negative control: a forged section's opening counts
  "reseal rotation Reseal RS_atopen.cfg fail"      # negative control: establishment judged at the opening
  "reseal rotation Reseal RS_closed.cfg pass"      # w with no opening noted, openings lost once: passes on only once opened (fail closed)
  "reseal rotation Reseal RS_closed_live.cfg pass" # ... and live
  "reseal rotation Reseal RS_exempt.cfg fail"      # negative control: w with no opening passed as V's own leaks
  "reseal rotation Reseal RS_exempt_lost.cfg fail" # negative control: openings lost by a restart counted as none (kept in memory only)
  "joint rotation JointMC J_gone.cfg pass"        # a forked holder sealed jointly: A's rotation needs nobody of M (spec/keys.md §12 Seal)
  "joint rotation JointMC J_stay.cfg pass"        # ... every member no fork removes reads A, with one admin of M staying
  "joint rotation JointMC J_wait_gone.cfg fail"   # negative control: waiting for M's merge stalls A's rotation
  "joint rotation JointMC J_newest.cfg fail"      # negative control: M sealed at its newest keyset leaks
  "jointrule rotation JointRule JR_every.cfg pass"    # a joint box blocked by departures only when every keyset misses one
  "jointrule rotation JointRule JR_party.cfg fail"    # negative control: per departed party leaks
  "jointrule rotation JointRule JR_any.cfg fail"      # negative control: blocked by any keyset leaves M out needlessly
  "depth0 rotation Depth0MC D0_nc.cfg pass"      # rule 4, no key cycles (notes/keys-holders.md, Key access)
  "depth0 rotation Depth0MC D0_nc3.cfg pass"
  "depth0 rotation Depth0MC D0_fa_flip.cfg pass" # mint admin removed: a keyless grant turns keyed
  "depth0 rotation Depth0MC D0_fa_dmerge.cfg pass" # liveness: a derived write is merged
  "depth0 rotation Depth0MC D0_rm_np_travel.cfg pass" # a removed writer below a holder: its removal travels with the knowing keyset (spec/keys.md §5, Carried lowerings)
  "depth0 rotation Depth0MC D0_rm_np.cfg fail"    # negative control: without travel W seals the knowing keyset it cannot open
  "depth0 rotation Depth0MC D0_rs_blind.cfg pass" # a node holding G's keysets but none of its boxes judges by order: the requirement holds (grants and re-seals record nothing, spec/validity.md §5.5 Box records)
  "depth0 rotation Depth0MC D0_readers.cfg fail" # negative control: Walk "rotator" leaks above (README)
  "depth0 rotation Depth0MC D0_gone_live.cfg pass" # a node's own departure blocks nothing (spec/keys.md §11 Blocked)
  "depth0 rotation Depth0MC D0_gone_role.cfg fail" # negative control: judging a holder only while in it re-seals into a leave-out
  "depth0 rotation Depth0MC D0_order.cfg pass"   # a keyset whose secret the node lacks is judged by order (spec/keys.md §11 Blocked)
  "depth0 rotation Depth0MC D0_destroyed.cfg pass"      # nobody below a destroyed holder reads what is written after (spec/keys.md §2 Closed)
  "depth0 rotation Depth0MC D0_destroyed_rec.cfg pass"  # ... two destroyed, one below the other
  "depth0 rotation Depth0MC D0_destroyed_live.cfg pass" # a destroyed holder: one rotation without it, no lockout (spec/keys.md §2 Closed)
  "depth0 rotation Depth0MC D0_destroyed_off.cfg fail:NoLeakDestroyed" # negative control: a destroyed holder boxed as any other keeps reading through it
  "depth0 rotation Depth0MC D0_relay.cfg pass"   # reader boxing: a reader re-seals a left-out holder only past its left-out record (issues/waits-on-a-designated-node.md)
  "depth0 rotation Depth0MC D0_relay_out.cfg fail:NoLeakOrder" # negative control: no left-out record, the reader re-seals at the keyset made before the removal
  "depth0 rotation Depth0MC D0_hostile.cfg pass" # a hostile reader's boxes force no rotation
  "depth0 rotation Depth0MC D0_hostile_nohold.cfg fail:HostileForcesNone" # negative control: a reader boxes a non-holder
  "depth0 rotation Depth0MC D0_hostile_noprec.cfg fail:HostileForcesNone" # negative control: a reader's box counts beside a rotator's
  "depth0 rotation Depth0MC D0_hostile_out.cfg pass" # a hostile reader's boxes to a left-out holder force at most one rotation per re-key of it
  "depth0 rotation Depth0MC D0_hostile_noout.cfg fail:HostileBounded" # negative control: a reader's box counts while its holder is left out at a current keyset
  "lockout rotation Lockout L_rogue.cfg pass"    # notes/keys.md (Lockouts)
  "lockout rotation Lockout L_none.cfg fail"     # negative control: no re-key
  "nohist rotation NoHistory X_names.cfg pass"            # grants without history (notes/history-less-grant.md)
  "nohist rotation NoHistory X_race.cfg pass"             # ... and with them it does (Roster)
  "nohist rotation NoHistory X_nohist_old.cfg fail"          # negative control: no floor
  "nohist rotation NoHistory X_nohist_oldadd.cfg fail"       # negative control: the History add without the carry rule
  "nohist rotation NoHistory X_nohist_nocarry.cfg fail"      # negative control: carry rule off
  "nohist rotation NoHistory X_nohist_nofloor.cfg fail"      # negative control: boxing rule off
  "nohist rotation NoHistory X_names_noroles.cfg fail"    # negative control: entries carry no roles secrets
  "nohist rotation NoHistory X_race_noroles.cfg fail"     # negative control: a grant beside one without history and no rotation never reaches the newcomer without roles secrets
  "nohist rotation NoHistory X_hostile.cfg pass"             # a hostile history-less writer rotating with any floor or listing
  "nohist rotation NoHistory X_gone.cfg pass"
  "nohist rotation NoHistory X_hostile_norotator.cfg fail"     # negative control: the carry rule blind to e's rotator
  "nohist rotation NoHistory X_acc_nogfloor.cfg fail"     # negative control: a history-less admin grants history
  "nohist rotation NoHistory X_cap_nocap.cfg fail"        # negative control: a floor above n
  "nohist rotation NoHistory X_hostile2_all.cfg fail"        # accepted lockout: a hostile writer's low-floor epoch after the grant misses the newcomer
  "nohist rotation NoHistory X_readd_fresh.cfg pass"      # a re-added member's new node opens what it read before its removal
  "nohist rotation NoHistory X_readd_fresh_noreadd.cfg fail" # negative control: the re-add boxes m only at the grant
  "nohist rotation NoHistory X_two_strict.cfg fail"       # accepted: two history-less adds at once each read content beside the other's
  "finalize rotation Finalize F_named_bogus.cfg pass" # notes/timed-ends.md
  "finalize rotation Finalize F_old_seed3.cfg fail"   # negative control: a name met by its commit alone
  "cover rotation Cover C_drop.cfg pass"         # notes/keys-establishment.md (Coverage)
  "cover rotation Cover C_dup.cfg pass"          # concurrent removals each pin
  "tail rotation Tail T_raise2.cfg pass"         # the pin over every small grant history (raises; T_raise, T_raise4 by hand)
  "tail rotation Tail T_fin2.cfg pass"           # ... (finalizes; T_fin by hand)
  "tail rotation Tail T_raise_old.cfg fail"      # negative control: the per-event attribution rule
  "tail rotation Tail T_fin_any.cfg fail"        # negative control: a named write pins without taking M down
  "tail rotation Tail T_chain.cfg pass"          # ... (an invalidator voided by another: validity not monotone)
  "tail rotation Tail T_chain_commit.cfg fail"   # negative control: an applied name met by holding its commit
  "tail rotation Tail T_fin_takes.cfg fail"      # negative control: an applied name met only where it takes (Live)
  "cover rotation Cover C_regrant_reader.cfg fail" # a reader's re-grant counts nowhere: its box opens for M until another cause rotates
  "cover rotation Cover C_leaver_keyless.cfg fail" # negative control: a leaver holding through a keyless grant counted (Holds)
  "withdrawn rotation Withdrawn W_met.cfg pass"         # a withdrawn epoch's secret goes nowhere: no leak (spec/keys.md §9 Uses)
  "withdrawn rotation Withdrawn W_met_live.cfg fail"    # where W is void e_R's names are unmet: neither M nor later holders get it
  "withdrawn rotation Withdrawn W_refuted.cfg fail"     # negative control: passing a refuted epoch on leaks where a re-grant is unseen
  "withdrawn rotation Withdrawn W_wait.cfg fail"        # negative control: waiting for the re-granter leaks where another admin's lowering is unseen
  "withdrawn rotation Withdrawn W_waitall_live.cfg fail" # negative control: waiting for every admin is safe and stalls
  "withdrawn rotation Withdrawn W_regrant_live.cfg fail" # an explicit re-grant of M unlocks it safely but nothing makes one
  "withdrawn rotation Withdrawn W_joiners.cfg pass"     # later holders only, M left out by names: safe and live for them
  "leftout rotation LeftOut LO_c.cfg pass"         # a left-out record names its causes: A's epoch is taken in only with them, and the record counts while one stands (spec/keys.md §12 Left out, Held keyset; LO_inv, LO_ign by hand)
  "leftout rotation LeftOut LO_rot.cfg pass"       # ... a rotation cause stands while held: an invalidated one costs a re-key
  "leftout rotation LeftOut LO_hostile.cfg pass"   # a hostile writer's records: one re-key per keyset named, none once removed and re-keyed past
  "leftout rotation LeftOut LO_cause.cfg pass"     # the alternative without the wait passes here too (its gap is a grant's record: notes/keys-holders.md, Left out)
  "leftout rotation LeftOut LO_inv_drop.cfg fail:Taken"   # negative control: a void cause let go though an epoch's record names it: that epoch waits for good (spec/validity.md §4 What a node keeps)
  "leftout rotation LeftOut LO_inv_old.cfg fail:Live"   # negative control: a record counting whatever its cause keeps M out once the cause is void
  "leftout rotation LeftOut LO_ign_old.cfg fail:Live"   # ... with M rotated only where no recorded keyset is current: a rotator judging by order never re-keys
  "leftout rotation LeftOut LO_voidunheld.cfg fail:NoLeak" # negative control: the rule without the wait: a record whose cause is not held counts nothing, a co-writer re-seals a keyset made before the cause
  "leftout rotation LeftOut LO_copyheld.cfg fail:NoUndo"   # negative control: a copy keeps only held causes, a co-writer drops the record
  "leftout rotation LeftOut LO_noadd.cfg fail:NoUndo"      # negative control: a keyset h recorded falsely is copied without the rotator's own cause
  "leftout rotation LeftOut LO_wait.cfg fail:NoChurn"      # negative control: A's keyset waits for its causes, a copied unheld one makes its rotator rotate again
  "leftout rotation LeftOut LO_anyrec.cfg fail:HostileEnds" # negative control: M re-keyed for a record whatever keyset it names
  "leftout rotation LeftOut LO_nofact.cfg fail:NoUndo"    # negative control: no record, a co-writer undoes the leave-out (churn)
  "leftout rotation LeftOut LO_nodue.cfg fail:Live"     # negative control: no rotation of M for a counting record
  "forkrot rotation ForkRot FR_m.cfg pass"          # a permanent fork on holder M, A valid on both sides: rotations stop (Quiet) with an epoch resting on a keyset held invalid foreign (spec/validity.md §5.4 Foreign)
  "forkrot rotation ForkRot FR_m_norec.cfg pass"    # ... without left-out records
  "forkrot rotation ForkRot FR_a.cfg pass"          # the fork on A: the other side's epochs invalid, nothing due by them (so under the rule as written too)
  "forkrot rotation ForkRot FR_am.cfg pass"         # the fork on A and M alike
  "forkrot rotation ForkRot FR_m_now.cfg fail:Quiet"      # negative control: every valid rotation supersedes, a box at an invalid keyset makes a rotation due: the sides rotate A in turn forever
  "forkrot rotation ForkRot FR_m_now_norec.cfg fail:Quiet" # ... without left-out records
  "forkrot rotation ForkRot FR_m_supsonly.cfg fail:Quiet" # negative control: a foreign epoch supersedes nothing but makes a rotation due
  "forkrot rotation ForkRot FR_m_dueonly.cfg fail:Quiet"  # negative control: a foreign epoch makes none due but supersedes
  "forkrot rotation ForkRot FR_m_exclude.cfg fail:Kept"   # negative control: such an epoch not established: no later epoch lists it, its content lost to later holders
  "forkdepth rotation ForkDepth FD_race.cfg pass"         # foreign at depth (spec/validity.md §5.4 Foreign): the honest race, a party removed from U reads no T content its knowing keyset reached the writer of
  "forkdepth rotation ForkDepth FD_race_u.cfg pass"       # ... with unprompted rotations of U and T
  "forkdepth rotation ForkDepth FD_fork.cfg pass"         # the fork two levels below T: rotations stop, each side seals U at its own keyset
  "forkcarry rotation ForkCarry FC_none_admins.cfg pass"   # trimmed forks trial (issues/forks.md, Trial build)
  "forkcarry rotation ForkCarry FC_none_writer.cfg fail:NoLeak"  # ... a side with no admin of Y: its writes count on the other side, passed on to the party it removed
  "forkcarry rotation ForkCarry FC_none_nopass.cfg fail:Readable" # ... without passing on: counting writes unreadable to later holders
  "forkcarry rotation ForkCarry FC_epoch_nopass.cfg pass"  # ... a write bound to the epoch it names
  "forkfilter rotation ForkFilter FF_pre.cfg pass"          # a fork as a filter (notes/forks-design.md): no cross-side leak, bounded rotations, pre-fork history kept
  "forkfilter rotation ForkFilter FF_grant.cfg pass"        # ... a grant to the forked holder after the fight, with switching
  "forkfilter rotation ForkFilter FF_noclosure.cfg fail:NoLeak"   # negative control: only the contested lowering filtered: the other side's epochs carry content across
  "forkfilter rotation ForkFilter FF_noclosure_quiet.cfg fail:Quiet" # ... and the sides re-key each other forever
  "forkfilter rotation ForkFilter FF_nocarry.cfg fail:NoLeak"     # negative control: an epoch not dropped for the lowering it carries: the other side re-seals its holder into it
  "forkfilter rotation ForkFilter FF_nobox.cfg fail:NoTake"       # negative control: a grant not dropped for the keyset it boxes at: the other side re-seals the thief
  "forkfilter rotation ForkFilter FF_nobind.cfg fail:Readable"    # negative control: a write not dropped for the epoch it names: it counts where nobody reads it
  "forkfilter rotation ForkFilter FF_switch_own.cfg fail:NoLeak"  # negative control: a node's own epochs kept across a switch: its old side's writes go to the thief
  "forkseed rotation ForkSeed FS_pernode.cfg fail:NoLeak"       # notes/forks-principle.md: negative control: F by main's probes (r2 no fight at side p): side p re-seals P into side z's epoch
  "forkseed rotation ForkSeed FS_reader.cfg fail:NoLeak"        # negative control: a left-out record stands only where its cause does: the other side re-seals Q
  "forkseed rotation ForkSeed FS_post_norec.cfg fail:NoTake"    # negative control: a grant leaving X out records nothing: the other side re-seals the thief
  "forkseed rotation ForkSeed FS_post_nostale.cfg fail:NoLeak"  # negative control: Stale ignores an excluded box: a write under the shared epoch reaches the removed party
  "forkseed rotation ForkSeed FS_preout_noleft.cfg fail:NoLeak" # negative control: X left out with nothing recorded does not block: a re-seal into the shared epoch, history to the other side
  "forkseed rotation ForkSeed FS_store_drop.cfg fail:Served"    # negative control: a no-order store drops what it excludes
  "forkseed rotation ForkSeed FS_seeds.cfg fail:NoLeak"         # negative control: only the trust set's seeds excluded
  "forkseed rotation ForkSeed FS_unapplied.cfg fail:Shared"     # negative control: every unapplied lowering, no fight: the plain race excludes pre-side writes
  "forkstore rotation ForkStore FT_rule.cfg pass"                  # notes/forks-principle.md, The store: a unit kept unread is judged by every side, a direct fight
  "forkstore rotation ForkStore FT_rule_wp.cfg pass"               # ... the third party on the other side
  "forkstore rotation ForkStore FT_text.cfg fail:Served"           # negative control: the head by validity at the walk's side: the other party's rotations are invalid there
  "forkstore rotation ForkStore FT_text_p.cfg fail:NoTheft"        # negative control: ... at a store on side p, any head key deletes: the removed party deletes under a third party's epoch
  "forkstore rotation ForkStore FT_union_head.cfg fail:NoTheft"    # negative control: every side's head, any head key deletes
  "forkstore rotation ForkStore FT_valid_lineage.cfg fail:NoTheft" # negative control: every valid epoch a head, deletes by lineage: a forged list descends from the other side's epoch
  "forkstore rotation ForkStore FT_union_lineage.cfg pass"         # every side's head, deletes by lineage: safe (the side rule less sibling heads)
  "forkstore rotation ForkStore FT_all.cfg fail:Compact"           # negative control: a Delete needs every side taking the stamp: no side compacts shared entries
  "forkwalk rotation ForkWalk FW_two.cfg pass"                     # notes/forks-principle.md, Roles and keys: exclusion never feeds the walk, two fights and a switch
  "forkwalk rotation ForkWalk FW_self.cfg pass"                    # ... a grant naming the lowering it enables
  "forkwalk rotation ForkWalk FW_two_strat.cfg fail:Agree"         # negative control: excluded grants leave the walk after F is read: a lowering applied and defeated
  "forkwalk rotation ForkWalk FW_two_strat_quiet.cfg fail:Quiet"   # ... and the node's own rotations are excluded at itself for good
  "forkwalk rotation ForkWalk FW_two_fix.cfg pass"                 # exclusion and the walk iterated: settles in this world
  "forkwalk rotation ForkWalk FW_self_fix.cfg fail:Fix"            # negative control: ... and has no fixpoint in this one
  "forkgrant rotation ForkGrant FG_rule.cfg pass"                  # a grant made on a side: no key access on the other, a box at a waiting keyset stale
  "forkgrant rotation ForkGrant FG_text.cfg fail:NoLeak"           # negative control: an excluded keyset read as not held: its box not stale
  "forkgrant rotation ForkGrant FG_reseal.cfg fail:NoTake"         # negative control: the other side seals its own keysets for the grant
  "forkgrant rotation ForkGrant FG_reseal_leak.cfg fail:NoLeak"    # ... and its rotation's history hands over the granter's side's writes
  "forkdepth rotation ForkDepth FD_fork_u.cfg pass"       # ... with an unprompted rotation of U per side
  "forkdepth rotation ForkDepth FD_fork_t.cfg pass"       # ... of T per side
  "forkdepth rotation ForkDepth FD_race_drop.cfg fail:NoLeak"     # negative control: a foreign keyset held invalid above (its list passes nothing on): the writer seals U at the removed party's keyset
  "forkdepth rotation ForkDepth FD_fork_builder.cfg fail:Live"    # negative control: a foreign keyset any valid keyset above (anchor, candidate): a side leaves U out of T for good (or the sides rotate in turn)
  "forkdepth rotation ForkDepth FD_fork_builder_nl.cfg fail:Live" # ... though rotations list no foreign epoch
  "forkdepth rotation ForkDepth FD_fork_list.cfg fail:Live"       # negative control: no anchor or candidate, but rotations list foreign epochs: the other side's list makes a side's own keyset stale above
  "forkdepth rotation ForkDepth FD_race_u_rekeylists.cfg fail:Quiet" # negative control: U's rotator reads current for the re-key by lists alone: a foreign keyset left out stays current, U re-keyed at every turn
  "forkdepth rotation ForkDepth FD_probe.cfg fail:ProbeStrip"     # probe: a rotation foreign at a side strips the box of an epoch still current there (spec/keys.md §5 Stale reads every box written)
  "planted rotation Planted P_leaveout.cfg pass"    # a secrets.0 snapshot leaves out records at epochs its writer has not verified (spec/keys.md §9 Established and current)
  "planted rotation Planted P_wait.cfg fail"        # negative control: waiting for every keyed epoch stops compaction for good
  "planted rotation Planted P_all.cfg fail"         # negative control: carrying everything bases a planted epoch
  "planted rotation Planted P_drop.cfg fail"        # negative control: covering what was left out loses a genuine grant's box
  "planted rotation Planted P_keyset.cfg fail"      # negative control: keyset-vouched basis loses older epochs once keys.0 compacts
  "kemkeys rotation KemKeys KK_due.cfg pass"            # KEM keys only where sealed to (spec/keys.md §1 Published KEM keys): a KEM-less current keyset the rule now asks for makes M's rotation due; M boxed again for good, nothing leaks
  "kemkeys rotation KemKeys KK_due_nocheck.cfg pass"    # ... without the granter's check: the due rotation alone brings M in
  "kemkeys rotation KemKeys KK_stale.cfg pass"          # ... the granter starting one keyset of M behind
  "kemkeys rotation KemKeys KK_written.cfg fail:temporal" # negative control: KEM keys decided when written only: a keyset written before M's rotator learns the grant leaves M out of A for good
  "kemkeys rotation KemKeys KK_fallback.cfg fail:NoLeak"  # negative control: Seal falls back below a KEM-less newest keyset, the removed party (or the public) opens content
  "kemkeys rotation KemKeys KK_stale_all.cfg fail:NoLeakAll" # a stale keyset of M, made without knowing the removal, is sealed to until M's newer keyset reaches the granter (the currency condition)
  "kemkeys rotation KemKeys KK_untold.cfg fail:temporal"  # finding: "due" with M's rotator never told of the grant (no stub of A): a KEM-less keyset leaves M out of A for good
  "kemkeys rotation KemKeys KK_sticky_untold.cfg pass"    # ... a keyset carrying a KEM key wherever the one it supersedes does: M boxed for good, untold
  "kemkeys rotation KemKeys KK_sticky_stale.cfg pass"     # ... from a stale keyset
  "stepkeys rotation StepKeys SK_evid.cfg pass"            # an outsider seals a holder by its step path: the store rule plus evidence on a sibling
  "stepkeys rotation StepKeys SK_writer.cfg pass"          # ... a writer's removal, bound once an admin steps
  "stepkeys rotation StepKeys SK_writer_all.cfg fail:NoLeakAll" # cost: an outsider lags a writer's rotation until an admin steps
  "stepkeys rotation StepKeys SK_store.cfg fail:temporal"  # negative control: the store rule alone: bootstrapped by a removed admin's branch, stuck there
  "stepkeys rotation StepKeys SK_deep.cfg fail:NoLeak"     # negative control: the deepest path: the removed admin grinds a deeper branch
  "stepkeys rotation StepKeys SK_nobind.cfg fail:NoLeak"   # negative control: steps bind no keysets: a Head answerer names the keyset
  "stepkeys rotation StepKeys SK_older.cfg fail:NoLeak"    # negative control: no Stale: a keyset an older step binds stays a candidate
  "stepkeys rotation StepKeys SK_any.cfg fail:NoLeak"      # negative control: no Foreign: a keyset bound off the path is a candidate
  "stepkeys rotation StepKeys SK_tid.cfg fail:NoForged"    # negative control: the tid commits to no unit: a forged path is taken as the thing's
  "entry rotation Entry NT_left.cfg pass"                 # a holder that cannot open X's newest rotation by its wrap (notes/stubs.md, Rejected), the design: the role commit boxing it also seals its blob key to it, served by a reader opening S toward it by role: a left-out reader, one past a dropped claim set, catch up; steps carry no per-holder box
  "entry rotation Entry NT_sync.cfg pass"                 # ... sync-only holders (one left out at first): no store stops for good
  "entry rotation Entry NT_sync_next.cfg fail:temporal" # negative control: a rotation not sealed to the sync-only holders it boxes: their stores stop
  "entry rotation Entry NT_sig.cfg pass"                  # ... a signalled reader enters while its signal stands
  "entry rotation Entry NT_sig_sync.cfg pass"             # ... a signalled sync-only holder
  "entry rotation Entry NT_rem.cfg pass"                  # ... a removed holder holds no later epoch
  "entry rotation Entry NT_rem_nojudge.cfg fail:NoGain"   # negative control: a rotation sealing to a removed holder
  "entry rotation Entry EN_left.cfg pass"                 # per-holder boxes in X's steps (Q1(a)/Q2(a)): a stranded reader's own held credential, sent with its Stranded message, gets it in
  "entry rotation Entry EN_left_next.cfg fail:temporal"   # finding: Q2(a) as written, a claim-keyed box in the next step: the reader stuck at the step past its keys never finds it
  "entry rotation Entry EN_sync.cfg pass"                 # boxes in steps: sync-only holders boxed in every step
  "entry rotation Entry EN_sync_next.cfg fail:temporal"   # finding: boxed only where a step bears a new sync key: a left-out sync-only store stays stopped
  "entry rotation Entry EN_sig.cfg pass"                  # boxes in steps: a signal's held credential standing in every step while the signal does
  "entry rotation Entry EN_sig_once.cfg fail:temporal"    # negative control: the signal's entry in one step only
  "entry rotation Entry EN_sig_bare.cfg fail:StepsBare"   # finding: boxes in steps put a box per signalled grant in X's steps, which a store keeping X unread counts
  "entry rotation Entry EN_rem.cfg pass"                  # boxes in steps: a removed holder (signalled, requesting) holds no later epoch
  "entry rotation Entry EN_rem_nojudge.cfg fail:NoGain"   # negative control: entries listed for a removed holder's seed
  "entry rotation Entry EN_copies.cfg fail:NothingKept"   # negative control: the deleted design, copies kept under the holder
  "derive derive EpochDerive S_dep.cfg pass"        # epoch-level derivation (notes/epoch-derivation.md): departures from D, concurrent salt rotations, self-removal
  "derive derive EpochDerive S_lower.cfg pass"      # ... lowering the record grant ends derivation
  "derive derive EpochDerive P_derived.cfg fail:ProbeKnowingDerived" # probe: a knowing write under a salt rotation's epoch is reachable
  "derive derive EpochDerive P_random.cfg fail:ProbeKnowingRandom"   # probe: ... under a random epoch
  "derive derive EpochDerive P_moved.cfg fail:ProbeMovedWithM"       # probe: a direct writer writes under an epoch moved with M, knowing y's removal
  "derive derive EpochDerive E_int.cfg fail:NoLeak"        # negative control: counters, not salts: concurrent bumps collide
  "derive derive EpochDerive E_nobump.cfg fail:NoLeak"     # negative control: no salt rotation at a departure from D
  "derive derive EpochDerive E_lower.cfg fail:NoLeak"      # negative control: derived epochs still count after the record grant is lowered
  "derive derive EpochDerive E_nomcover.cfg fail:NoLeak"   # negative control: a derived epoch ignores its epoch of M's coverage
  "derive derive EpochDerive E_unkeyed.cfg fail:ReachM"    # negative control: M without a KEM key: a direct writer's random rotation leaves M out
  "derive derive EpochDerive E_deriveonly.cfg fail:NoStuck" # negative control: no random rotations: a direct writer cannot rotate
  "steps steps Steps promo.cfg pass"          # steps under the tid (spec/sync-store.md §2): concurrent promotions, a stale promoter, the clock-free head
  "steps steps Steps junk.cfg pass"           # ... a junk step healed by one due step
  "steps steps Steps hostile.cfg pass"        # ... a fellow holder's forged steps move no head
  "steps steps Steps catchup.cfg pass"        # ... stores move stores with the admin gone
  "steps steps Steps grantee.cfg pass"        # ... a history-less grantee opens through Head under compaction
  "steps steps Steps grantee_rm.cfg pass"     # ... with a removed admin
  "steps steps Steps C_subset.cfg fail:NoCapture"   # negative control: stores judge without a part outside X's admin parts
  "steps steps Steps C_noroster.cfg fail:NoCapture" # negative control: stores count any recorded step
  "steps steps Steps C_mono.cfg fail:NoCapture"     # negative control: a store head never moves back
  "steps steps Steps C_ts.cfg fail:ClockFree"       # negative control: trees ranked by root ts
  "steps steps Steps C_ts_live.cfg fail:NoStorm"    # negative control: ... a stale later root costs extra steps
  "steps steps Steps C_stamp.cfg fail:temporal"     # negative control: role commits taken only from nodes able to stamp
  "steps steps Steps C_link.cfg fail:temporal"      # negative control: the grantee's credential is a step carried in the link
  "depjoint depjoint DepJoint J_dep.cfg pass"       # the proposal's parts together, roles derived or boxed (notes/epoch-derivation.md): grants outside M, removal and self-removal of x
  "depjoint depjoint DepJoint J_m.cfg pass"         # ... y removed from M, M rotations, h a writer outside M (finding 1: h rotates random)
  "depjoint depjoint DepJoint J_low1.cfg pass"      # ... the record grant lowered to read
  "depjoint depjoint DepJoint J_low0.cfg pass"      # ... to nothing
  "depjoint depjoint DepJoint P_knowing.cfg fail:ProbeKnowing" # probe: a write knowing a departure is reachable
  "depjoint depjoint DepJoint P_kem.cfg fail:ProbeKEM"         # probe: h seals a random epoch to M's KEM key
  "depjoint depjoint DepJoint P_remy.cfg fail:ProbeRemY"       # probe: after y leaves M, the store takes h's new random write epoch
  "depjoint depjoint DepJoint P_hrand.cfg fail:ProbeHRand"     # probe: h rotates and writes knowing y's removal
  "depjoint depjoint DepJoint E_recon.cfg fail:NoMLeak"        # negative control: a write grant boxes the derived write epoch
  "depjoint depjoint DepJoint E_reconstale.cfg fail:NoStale"   # ... and boxed write rotates derived: the removed grantee derives it from M's scalar
  "depjoint depjoint DepJoint E_nocover.cfg fail:NoStale"      # negative control: the store takes stamps under a non-covering epoch
  "depjoint depjoint DepJoint E_f1.cfg fail:NoLeak"            # the re-box design: a writer outside M encrypts under the named epoch after M rotates
  "depjoint depjoint DepJoint E_f1stale.cfg fail:NoLeak"       # negative control: a boxed role's frozen epoch is not stale by M's keyset outside M
  "depcarry depcarry DepCarry C_x.cfg pass"          # carriage with keys (notes/representation.md): x removed from D while it makes a random rotation
  "depcarry depcarry DepCarry C_g.cfg pass"          # ... g removed from group R (held at sync), y removed from M
  "depcarry depcarry DepCarry C_yr.cfg pass"         # ... y removed from M while x makes a random rotation
  "depcarry depcarry DepCarry C_spoof.cfg pass"          # ... x, a reader outside M, names a made-up epoch of M: invalid (spec/keys.md §4 Boxes)
  "depcarry depcarry DepCarry E_spoof.cfg fail:Conv"     # negative control: a name by a writer outside M counts: D's head sticks at the made-up epoch
  "depcarry depcarry DepCarry C_pubkey.cfg pass"     # no re-box rules, M's public key record: Conv holds (E_split is the model's own gap)
  "depcarry depcarry DepCarry P_h.cfg fail:ProbeH"   # probe: h holds a write made knowing y's removal
  "depcarry depcarry DepCarry P_g.cfg fail:ProbeG"   # probe: g keeps such a write unread
  "depcarry depcarry DepCarry E_carry.cfg fail:NoServe"      # negative control: a write at a derived epoch taken before the re-box
  "depcarry depcarry DepCarry E_split.cfg fail:Conv"         # negative control: boxes of D name no epoch of M: D-only holders never learn D's head moved
  "depcarry depcarry DepCarry E_claim.cfg fail:Conv"         # negative control: no claim keys: a direct holder behind never catches up
  "depcarry depcarry DepCarry E_syncclaim.cfg fail:Conv"     # negative control: no sync-level claim key: g, holding R at sync, never catches up at m
  "depcarry depcarry DepCarry E_hist.cfg fail:Conv"          # negative control: grants and rotations box no past epochs
  "depcarry depcarry DepCarry E_points.cfg fail:Conv"        # negative control: opens only of key-minted things: h never opens D
  "depcarry depcarry DepCarry E_cover.cfg fail:NoServe"      # negative control: a current epoch not covering a known departure opens whole
  "depcarry depcarry DepCarry E_syncdue.cfg fail:NoServe"    # negative control: a departure from R at sync makes no rotation of D due
  "depcarry depcarry DepCarry E_listing.cfg fail:Conv"       # negative control: a dropped record resumes at the log's end
  "depcarry depcarry DepCarry E_credlog.cfg fail:NoServe"    # negative control: an open judged once per record, not at credential changes
  "depcarry depcarry DepCarry E_f1.cfg fail:NoServe"         # the re-box design: x writes under the named epoch knowing y left M (notes/epoch-derivation.md)
  "depcarry depcarry DepCarry E_f1stale.cfg fail:NoServe"    # negative control: D boxed, a frozen epoch not stale by M's keyset outside M
  "depcarry depcarry DepCarry E_mixed.cfg fail:Conv"         # negative control: m follows M's epochs for D, boxed: it writes under a derived epoch x and R lack
  "depcarry depcarry DepCarry P_xw.cfg fail:ProbeXW"         # probe: D boxed, x rotates and writes knowing y's removal
  "depcarry depcarry DepCarry E_f2.cfg fail:Conv"            # the re-box design, the derived step secret: x's may-grant grant gives h no claim
  "depcarry depcarry DepCarry C_f2.cfg pass"                 # ... with one step secret formula, h opens by its claim
  "depcarry depcarry DepCarry C_boxg.cfg pass"               # the two role states (D boxed): g removed from R, y removed from M
  "depcarry depcarry DepCarry E_f2box.cfg fail:Conv"         # negative control: D boxed, x's may-grant grant at a frozen epoch, the derived step secret: h gets no claim
  "freeze freeze Freeze C_der.cfg pass"                      # the freezing grant (notes/epoch-derivation.md): sync-only, concurrent, junk freezes, M closing
  "freeze freeze Freeze C_derw.cfg pass"                     # ... no writer acting
  "freeze freeze Freeze C_rnd.cfg pass"                      # baseline: a random D
  "freeze freeze Freeze C_rndw.cfg pass"
  "freeze freeze Freeze E_key.cfg fail:NoRefuse"             # negative control: the step key in the frozen keyset; a sync-only granter cannot freeze
  "freeze freeze Freeze E_junkkey.cfg fail:ReaderClaims"     # negative control: ... a junk one denies a later reader's grantee its claim
  "freeze freeze Freeze E_first.cfg fail:HeldNoWriter"       # negative control: only the first freeze by key order counts
  "freeze freeze Freeze E_record.cfg fail:HeldNoWriter"      # negative control: a frozen epoch ends with the record grant
  "freeze freeze Freeze E_box.cfg fail:MSideHeld"            # negative control: M's side holds what the box to M carries; a junk freeze strands it
  "freeze freeze Freeze E_refreeze.cfg fail:HeldNoWriter"    # negative control: a grant boxes a derivation no frozen keyset names without writing one
  "rotboxed rotboxed RotBoxed S_box.cfg pass"                # what makes a derived role boxed: a box or a rotation, whatever became of its grant
  "rotboxed rotboxed RotBoxed E_rot.cfg fail:Gone"           # negative control: a rotation alone; a void freeze leaves its grantee the derived epoch
  "rotboxed rotboxed RotBoxed E_grant.cfg fail:Gone"         # negative control: a grant alone; a void grant without history leaves its grantee its epoch
  "converge converge Converge CV_flip.cfg pass"            # re-judgement over standing offers (notes/convergence-design.md): a validity flip, a let-go voider fetched back
  "converge converge Converge CV_cover.cfg pass"           # ... a cover that stops covering (a purged replacer): fetched back from a holder
  "converge converge Converge CVC_declined.cfg fail:temporal" # today: no row for an entry declined on arrival, never fetched once valid
  "converge converge Converge CVC_letgo.cfg fail:temporal"    # today: a role commit let go as giving nothing is forgotten, never fetched once it gives
  "converge converge Converge CVC_record.cfg fail:temporal"   # today: a drop under a cover stays while the cover is held, purged replacer or not
  "converge converge Converge CVC_relog.cfg fail:temporal"    # adversary: logging again bounded, a Delete on stale inputs: the deleter turns take with no row and no route
  "converge converge Converge CVC_relog_first.cfg fail:temporal" # ... even with every input a Delete reads first at the source: the holder spent its logging before the input reached it
  "converge converge Converge CV_relog_ground.cfg pass"       # ... with that, and any input moving at the holder a change of ground
  "converge converge Converge CVC_relog_groundonly.cfg fail:temporal" # ... the ground rule without inputs first
  "converge converge Converge CV_budget.cfg pass"             # a row not kept past the budget marks the source; the next input move pulls it from the start
  "converge converge Converge CVC_budget.cfg fail:temporal"   # ... no mark: the declined entry's row is gone and its verdict turning take fetches nothing
  "converge converge Converge CV_budget_cover.cfg pass"       # the mark beside bounded logging, inputs first and the ground rule
  "incarnation converge Incarnation IN_record.cfg pass"          # incarnation rule: an acknowledged statement counts only against the record incarnation it was taken under; a restore with no cursor in play states again; a restart never does (Cheap)
  "incarnation converge Incarnation INC_record.cfg fail:temporal" # today: detection by cursor alone, none in play: the lost statement is never sent again
  "incarnation converge Incarnation INC_counter.cfg fail:temporal" # negative control: a plain record write counter: a write after the restore reaches the lost position
  "incarnation converge Incarnation IN_unit.cfg pass"            # a source that drops S and keeps it again: a position of another unit-log incarnation lists from the start
  "incarnation converge Incarnation INC_unit.cfg fail:temporal"  # negative control: resumed from the stored position, the view keeps what the source no longer shows
  "incarnation converge Incarnation IN_class.cfg pass"           # a stub widening to reader: the class is part of what a position counts against
  "incarnation converge Incarnation INC_class.cfg fail:temporal" # negative control: kept position, the entries a stub was not served are never shown
  "routes converge Routes RT_loser.cfg pass"                # routes rule: a frontier drop under an epoch the holder lacks, read through the copy at its certificate epoch
  "routes converge Routes RT_winner.cfg pass"               # ... a write making the holder's void grant stand, under an epoch it takes only after
  "routes converge Routes RT_alone.cfg pass"                # ... a removal that went alone, logged under the covering rotation's epoch
  "routes converge Routes RT_grows.cfg pass"                # ... an entry that becomes ending after it was logged
  "routes converge Routes RTC_unread.cfg fail:temporal"     # today: no copy on the unit's own thing
  "routes converge Routes RTC_alone.cfg fail:temporal"      # today: no copy; the removal's body is under an epoch the holder lacks
  "routes converge Routes RTC_newest.cfg fail:temporal"     # negative control: the copy at the newest epoch boxed to the holder, which the winner takes only after
  "routes converge Routes RTC_spent.cfg fail:temporal"      # negative control: a spent credential keyed on the rotations alone: a copy logged after the close never reopens
  "routes converge Routes RTC_grows.cfg fail:temporal"      # negative control: ending judged when logged
  "heads heads Heads H_epoch.cfg pass"        # the head as current write epochs, no admin step (notes/write-authority.md): a writer's lowering, junk keys, forgeries
  "heads heads Heads H_fork.cfg pass"         # ... two writers, concurrent rotations
  "heads heads Heads HC_step.cfg fail:NoStale"     # today's rule: only an admin's step moves the head, admin offline
  "heads heads Heads HC_noroster.cfg fail:NoStale" # negative control: the store counts rotations unjudged
  "heads heads Heads HC_placed.cfg fail:NoStale"   # negative control: stamps under any valid epoch, superseded too
  "heads heads Heads HC_nocover.cfg fail:NoStale"  # negative control: a current epoch not covering a held lowering (a concurrent rotation boxed x)
  "netstream net MCStream S_loss.cfg pass"
  "netstream net MCStream S_restore.cfg pass"
  "netstream net MCStream S_copies.cfg pass"
  "netstream net MCStream S_join.cfg pass"
  "netstream net MCStream S_oneway.cfg pass"
  "netstream net MCStream S_live.cfg pass"
  "netstream net MCStream SN_inc.cfg fail"
  "netstream net MCStream SN_copies.cfg fail"
  "netstream net MCStream SN_infer_lit.cfg fail"
  "netstream net MCStream SN_infer_knew.cfg fail"
  "netstream net MCStream SN_joindur.cfg fail"
  "netstream net MCStream SN_joinans.cfg fail"
  "netstream net MCStream SN_lostolder.cfg fail"
  "netstream net MCStream SN_cursor.cfg fail"
  "netstream net MCStream SN_gate.cfg fail"
  "netstream net MCStream SN_bothpull.cfg fail"
  "netstream net MCStream SN_sreconcile.cfg fail"
  "netstream net MCStream SN_rearm.cfg fail"
  "netstream net MCStream SN_history.cfg fail"
  "netstream net MCStream SN_listdels.cfg fail"
  "netstream net MCStream SN_servehalf.cfg fail"   # negative control: caught up from the pulling half alone (CaughtUpServed)
  "netstream net MCStream SN_applied.cfg fail"     # negative control: served to the end counted before the peer's Applied
  "netstream net MCStream SN_pres.cfg fail"        # finding: only a trimmed listing replaces presence (the spec as written)
  "netstream net MCStream SN_trim.cfg fail"        # negative control: no trimmed reply below the deletion horizon (PresenceSound)
  "netstream net MCStream SN_echotold.cfg fail:PresenceSound" # negative control: an applied send counts though the requester took it not and told nothing (PresenceSound)
  "netstream net MCStream SN_echocount.cfg fail:PresenceComplete" # negative control: the filter without counting applied sends (PresenceComplete)
  "netstream net MCStream SN_echodurable.cfg fail:PresenceComplete" # negative control: the peer's count kept across connections (PresenceComplete)
  "netstream net MCStream SN_echoanchor.cfg fail:PresenceSound" # negative control: no anchor, b restored from before it took the entry is counted holding it (PresenceSound)
  "netstream net MCStream SN_echocheck.cfg fail:PresenceSound" # negative control: the held anchor replaced before a reply checked it (PresenceSound)
  "netstream net MCStream SN_echowait.cfg fail:PresenceSound" # negative control: a waiting anchor carried across connections, its counts taken at once (PresenceSound)
  "netstream net MCStream S_reportwin.cfg pass"      # every applied page reports, a listing's too
  "netstream net MCStream SN_reportwin.cfg fail:PresenceComplete" # negative control: a listing reports at its end and the server counts its newest page alone (PresenceComplete)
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
  "netshared net MCShared TN_pending.cfg fail"
  "netshared net MCShared TN_ack.cfg fail"
  "netshared net MCShared TN_untilack.cfg fail"
  "netshared net MCShared TN_arrival.cfg fail"
  "netshared net MCShared TN_tag.cfg fail"
  "netshared net MCShared TN_until.cfg fail"
  "netshared net MCShared TN_genbase.cfg fail"
  "netshared net MCShared TN_reconcile.cfg fail"
  "netshared net MCShared TN_retest.cfg fail"
  "netshared net MCShared TN_decline.cfg fail"
  "netshared net MCShared TN_report.cfg fail"
  "netshared net MCShared TN_cursorrep.cfg fail"
  "netshared net MCShared TN_offergate.cfg fail"
  "netshared net MCShared TN_reptested.cfg fail"
  "netopen net MCOpen O_rk.cfg pass"               # spec/sync-opens.md §4, the one open rule: a reader and a store granted later
  "netopen net MCOpen O_kk.cfg pass"               # ... two stores
  "netopen net MCOpen O_pub.cfg pass"              # ... Adv holds only public values
  "netopen net MCOpen O_none.cfg pass"             # Adv holds no value of S, shows junk
  "netopen net MCOpen ON_side.cfg fail:Safe"       # negative control: no side byte, a claim signature is reflected
  "netopen net MCOpen ON_answer.cfg fail:Safe"     # negative control: a tester opens without a valid answer
  "netopen net MCOpen ON_old.cfg fail:Safe"        # negative control: an older step's proof opens whole
  "netopen net MCOpen ON_endhead.cfg fail:Safe"    # negative control: a head move ends no open
  "netopen net MCOpen ON_claimold.cfg fail:Safe"   # negative control: a claim bound to an older epoch counts
  "netopen net MCOpen ON_proofpub.cfg fail:Safe"   # negative control: the proof from the public sync key
  "netopen net MCOpen ON_deposit.cfg fail:Safe"    # negative control: a deposit key's Hit opens
  "netopen net MCOpen ON_dialer.cfg fail:Safe"     # negative control: the dialer trusts the key it dialed
  "netopen net MCOpen ON_class.cfg fail:ClassRight" # negative control: the class from the credential
  "netopen net MCOpen ON_noclaim.cfg fail:temporal" # negative control: no claims, a holder granted later never opens
  "netmember net NetMember M_cap.cfg pass"          # notes/opens-design.md: ended service by entry: what ends the epoch, what boxes B once its claim is proven (removal logged in any order, regrant, drop); a removed holder served out closes
  "netmember net NetMember M_member.cfg pass"       # ... membership a function of replicated statements (A's toggles, stub widening, resend), served out closing
  "netmember net NetMember M_memberb.cfg pass"      # ... B's toggles
  "netmember net NetMember MN_caphold.cfg fail:Complete"   # negative control: the requester follows the cursor while ended
  "netmember net NetMember MN_caprejoin.cfg fail:Complete" # negative control: no join again once whole
  "netmember net NetMember MN_capfirst.cfg fail:Complete"  # negative control: an end told after stream messages passing it
  "netmember net NetMember MN_cap.cfg fail:Safe"           # negative control: no ended service, a removed holder served what was written after
  "netmember net NetMember MN_poscap.cfg fail:Safe"        # negative control: the position rule (a ceiling in receipt order)
  "netmember net NetMember MN_claimserve.cfg fail:Complete" # negative control: no entry boxing an ended member served: granted again, it never takes its epoch
  "netmember net NetMember MN_endedjoin.cfg fail:Complete"  # negative control: a member told ended is not joined (ended before its join)
  "netmember net NetMember MN_widenrejoin.cfg fail:Complete" # negative control: no join again when told ended again (a box logged before the claim)
  "netmember net NetMember MN_tellfirst.cfg fail:NoRefusal" # negative control: acting before stating a change
  "netmember net NetMember MN_resend.cfg fail:Agree"       # negative control: a statement lost with its connection not sent again
  "netmember net NetMember MN_instant.cfg fail:Complete"   # negative control: a change stated only later
  "netmember net NetMember MN_widen.cfg fail:Complete"     # negative control: a stub widening to read keeps its stub position
  "netmember net NetMember MN_donewait.cfg fail:Served"   # negative control: an ended open closed as its holder is removed, before it was served out
  "netmember net NetMember MN_linger.cfg fail:Goes"       # negative control: a removed holder's ended open stays for good
  "nethold net MCHold H_quiet.cfg pass"            # hold/log/delete per unit (net/README.md)
  "nethold net MCHold H_head.cfg pass"
  "nethold net MCHold H_meet.cfg pass"
  "nethold net MCHold H_full1.cfg pass"            # a full store: a carrier it lacks counts as held
  "nethold net MCHold H_full2.cfg pass"
  "nethold net MCHold H_expire.cfg pass"           # tombstones expire
  "nethold net MCHold H_hostile.cfg pass"           # a hostile writer deleting at K
  "nethold net MCHold H_live.cfg pass"             # liveness: settles
  "nethold net MCHold HN_stand.cfg fail"           # negative control: no stand, log-liar loop (Bounded)
  "nethold net MCHold HN_standfall.cfg fail"       # negative control: stand blind to a fall, the cover fell and b stays deleted
  "nethold net MCHold HN_fallany.cfg fail"         # negative control: only a fall of a held part ends the stand
  "nethold net MCHold HN_fresh.cfg fail"           # negative control: logged again under the tombstoned blob ID
  "nethold net MCHold HN_known.cfg fail"           # negative control: carrier from own store, not K's stream (Carried)
  "nethold net MCHold HN_readers.cfg fail"         # negative control: a Delete between readers (NoLoss)
  "nethold net MCHold HN_rolefirst.cfg fail"       # negative control: logged again before K takes x
  "nethold net MCHold HN_delview.cfg fail"         # negative control: a delete ignores a role commit K showed
  "nethold net MCHold HN_full.cfg fail"            # negative control: a full store waits for a carrier it refuses
  "nethold net MCHold HN_invalid.cfg fail"         # negative control: a snapshot dropped as invalid blocks establishment
  "nethold net MCHold HN_ownlog.cfg fail"          # negative control: the author keeps a covered body in its log (Settles)
  "nethold net MCHold HL_capjunk.cfg fail"         # an invalid body is never deleted at peers, so it holds a full store's room
  "nethold net MCHold HN_standhead.cfg pass"       # rule not needed here: stand ground without the head
  "nethold net MCHold HN_snap.cfg pass"            # rule not needed here: no unheld-snapshot clause
  "nethold net MCHold H_keep.cfg pass"            # b kept: must-hold whatever covers it
  "nethold net MCHold H_xfall.cfg pass"            # x falls: c fetched back where dropped as invalid
  "nethold net MCHold H_restart.cfg pass"          # restarts, the stand durable in the record
  "nethold net MCHold HN_mustdrop.cfg fail"        # negative control: a must-hold body covered and dropped
  "nethold net MCHold HN_invaliddel.cfg fail"      # negative control: a body dropped as invalid deleted at K (NoLoss once x falls)
  "nethold net MCHold HN_fixpoint.cfg fail"        # negative control: acting on c's verdict from before x was taken
  "nethold net MCHold HN_durable.cfg fail"         # negative control: a restart loses the stand (Bounded)
  "netkeep net MCKeep K_all.cfg pass"              # a node keeping S unread follows its own grant: drops its copy at a head past its keys, a re-grant re-fetches
  "netkeep net MCKeep K_nohead.cfg pass"           # granted before any Register: no head, first box late
  "netkeep net MCKeep K_fake.cfg pass"             # a hostile box of a self-made epoch hides nothing and keeps nothing
  "netkeep net MCKeep KN_keep.cfg fail"            # negative control: keeps its copy at a head past its keys
  "netkeep net MCKeep KN_open.cfg fail"            # negative control: past its keys, shows every held secret
  "netkeep net MCKeep KN_shownone.cfg fail"        # negative control: past its keys, shows nothing (a later re-grant never re-fetches)
  "netkeep net MCKeep KN_take.cfg fail"            # negative control: takes at a head past its keys
  "netkeep net MCKeep KN_droppath.cfg fail"        # negative control: a stop shreds the path too (stops loop)
)

module=${1:-}
shift || true
dir="" tla=""
for line in "${instances[@]}"; do
  read -r m d t _ <<<"$line"
  [ "$m" = "$module" ] && dir=$d tla=$t
done
if [ -z "$dir" ]; then
  echo "usage: $0 sync|sides|rotation|reseal|joint|jointrule|depth0|lockout|nohist|finalize|cover|tail|withdrawn|leftout|forkrot|forkdepth|forkseed|forkstore|forkwalk|forkgrant|planted|firekey|kemkeys|entry|derive|depjoint|depcarry|steps|heads|converge|incarnation|routes|netstream|netshared|netopen|netmember|nethold|netkeep [cfg...]" >&2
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
