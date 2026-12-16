#!/usr/bin/env bash
# Run one TLA+ module's TLC instances. Usage: run.sh <module> [cfg...]
#   <module>: unjudged, forkend, rosterserved, actorremovals, keyrot, openkem, storestamps, forkkeys, hostilerot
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
  "forkend forks ForkEnd FE_all.cfg pass"                   # issues/fork-ends-when-a-party-is-removed-everywhere.md: ended forks a least fixpoint, any order
  "forkend forks ForkEnd FE_probe.cfg fail:NeverEnds"       # probe: a fork ends
  "forkend forks ForkEnd FE_one.cfg fail:One"               # finding: both parties removed on every side, two winners
  "forkend forks ForkEnd FE_stays.cfg fail:Stays"           # finding: the loser's backdated removal of the ender reopens the fork
  "forkend forks ForkEnd FE_stays_final.cfg pass"           # ... with none, an end stays
  "actorremovals keys ActorRemovals AR_eager.cfg pass"            # spec/sync-judgement.md §2 Logs: every end inside an actor that makes no key travels at once, in the clear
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
  "keyrot keys KeyRot KR_chain.cfg pass"                  # spec/keys.md §4, §5: a removal two actors down (case 1): closes one actor at a time, P opens nothing at rest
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
  "openkem keys OpenKem OK_sides.cfg pass"                  # spec/sync-opens.md §2: a party answering for every current key of the actor on one side is served, nobody else
  "openkem keys OpenKem OK_fork.cfg pass"                   # ... the actor forked: each side's members are served
  "openkem keys OpenKem OK_forge.cfg pass"                  # ... a removed writer of the actor signing key records: they fall once its removal is held
  "openkem keys OpenKem OK_behind.cfg pass"                 # ... the peer hears of the actor only through a member
  "openkem keys OpenKem OKC_any.cfg fail:NoWrong"           # negative control: one current key is enough: a concurrent rotation made without the removal lets P in
  "openkem keys OpenKem OKC_ever.cfg fail:NoWrong"          # negative control: any key the peer holds (opens by old keys)
  "openkem keys OpenKem OKC_all_fork.cfg fail:GetsIn"       # negative control: every side's keys asked for: a fork locks both sides' admins out
  "openkem keys OpenKem OKC_noevidence.cfg fail:NoWrong"    # negative control: a key record counted whatever role signed it
  "openkem keys OpenKem OKC_probe.cfg fail:Probe"           # probe: P is served after a removal exists (by a peer that has not heard)
  "storestamps keys StoreStamps SS_now.cfg pass"            # spec/sync-store.md §4: stamps judged by the roster held now, writers stamp what a store lacks, roles first
  "storestamps keys StoreStamps SS_nodeposit.cfg pass"      # ... no deposits, the depositor reaching a writer
  "storestamps keys StoreStamps SSC_nodeposit_away.cfg fail:HonestKept" # what leaving deposits out costs: a write by a non-writer of T waits for a writer of T
  "storestamps keys StoreStamps SSC_norestamp.cfg fail:HonestKept" # negative control: nobody stamps a removed writer's valid entries: a store joining late never holds them
  "storestamps keys StoreStamps SSC_date.cfg fail:NoLateTake" # negative control: a stamp taken by the time it claims
  "storestamps keys StoreStamps SSC_relay.cfg fail:NoLateTake" # negative control: a store takes from another store whatever that one holds
  "storestamps keys StoreStamps SSC_rolesafter.cfg fail:GenBound" # negative control: content judged before the role writes are handed over: W deletes again and again
  "storestamps keys StoreStamps SSC_probe.cfg fail:Probe"   # probe: the world comes to rest
  "forkkeys keys ForkKeys FK_rule.cfg pass"                # spec/keys.md §1, §7: a key record counts only where its base is applied; a history carries a key of its own side, or of a side void for good
  "forkkeys keys ForkKeys FKC_any.cfg fail:Bounded"        # negative control: a key record counts wherever its writer does: the sides rotate against each other without end
  "forkkeys keys ForkKeys FKC_carryall.cfg fail:NoOpen"    # negative control: a node that switched sides carries the other side's keys in its history
  "forkkeys keys ForkKeys FKC_carrycounts.cfg fail:EndKeeps" # negative control: only keys that count are carried: the winner never reads what was written on the side that ended
  "forkkeys keys ForkKeys FKC_probe_both.cfg fail:ProbeBoth" # probe: C writes on both sides
  "forkkeys keys ForkKeys FKC_probe_end.cfg fail:ProbeEnd"  # probe: a fork ends at rest with a write made on the losing side
  "hostilerot keys HostileRot HR_rule.cfg pass"            # spec/keys.md §4 Due: a hostile writer of an actor: honest members read whenever nothing is due, its removal heals, at most two rotations of each thing above per record it signs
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
