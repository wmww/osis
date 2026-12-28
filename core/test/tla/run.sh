#!/usr/bin/env bash
# Runs GrantsServed.tla's TLC instances: run.sh [cfg...]   (no cfg: every one below; RS_full alone is a
# whole hold). Run by the branch that edits the model or its spec sections. TLC_WORKERS: default 1, inside
# a tools/heavy hold every core. TLC_KEEP_LOGS=<dir> copies each log there. Downloads tla2tools.jar
# into ~/.cache/tla/ if missing. Exits 1 on a TLC error or a result other than the one listed: a
# `fail:<Name>` is a negative control or an open finding, and must fail on that property.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
jar=${TLA_JAR:-$HOME/.cache/tla/tla2tools.jar}
if [ -n "${HEAVY_HELD:-}" ]; then workers=${TLC_WORKERS:-auto}; else workers=${TLC_WORKERS:-1}; fi

# cfg expect
instances=(
  "RS_full.cfg pass"
  "RS_line.cfg pass"
  "RS_star.cfg pass"
  "RS_fork.cfg pass"
  "RS_founder.cfg pass"
  "RS_hostile.cfg pass"
  "RS_line_given.cfg fail:Converge"            # open finding: two actors, each revoked and granted again by the other's admin, meet only each other: neither serves the other
  "RS_line_shown.cfg pass"                     # ... each showing its newer grant to a node it knows as revoked: they meet
  "RSC_shown_later.cfg fail:NoLater"           # ... its cost: a node truly revoked is shown one later grant
  "RSC_nointro.cfg fail:Converge"              # negative control: two actors who each lack the other's grant
  "RSC_nopass.cfg fail:NoLoop"                 # negative control: a revoked node forgets without telling a linked node behind
  "RSC_causal.cfg fail:NoLater"                # negative control: a write handed on without what its author held: a revoked node reads a later end
  "RSC_side.cfg fail:NoLoop"                   # negative control: forgetting T forgets the side of a fork: the other side lets it in again
  "RSC_saw.cfg fail:NoLaterSaw"                # open finding: an admin told of an end it cannot hand on writes a grant a node not told serves to the revoked one
  "RSC_key.cfg fail:NoLater"                   # negative control: served by possession of the thing's key
  "RSC_silent.cfg fail:Learns"                 # negative control: one whose role ended is told nothing
)

if [ ! -f "$jar" ]; then
  mkdir -p "$(dirname "$jar")"
  curl -sSL -o "$jar.tmp" https://github.com/tlaplus/tlaplus/releases/latest/download/tla2tools.jar
  mv "$jar.tmp" "$jar"
fi
# TLC's states on disk under target/, never tmpfs /tmp (memory is the constraint)
mkdir -p "$here/../../../target"
meta=$(mktemp -d "$here/../../../target/tlc.XXXXXX")
trap 'rm -rf "$meta"' EXIT
failed=0
for line in "${instances[@]}"; do
  read -r cfg expect <<<"$line"
  [ $# -eq 0 ] || [[ " $* " == *" ${cfg%.cfg} "* || " $* " == *" $cfg "* ]] || continue
  log="$meta/$cfg.log"
  (cd "$here" && java -XX:+UseParallelGC -cp "$jar" tlc2.TLC -workers "$workers" \
     -metadir "$meta/states" -config "$cfg" GrantsServed) >"$log" 2>&1 || true
  rm -rf "$meta/states"
  got=error
  if grep -q 'No error has been found' "$log"; then got=pass
  elif grep -qE "(Invariant|Action property) ${expect#fail:}( of next-state relation)? is violated" "$log"; then got=$expect
  elif [ "$expect" = fail:temporal ] && grep -q 'Temporal properties were violated' "$log"; then got=$expect; fi
  if [ "$got" = "$expect" ]; then verdict=ok; else verdict=FAILED failed=1; fi
  printf '%-24s %-14s %s  %s\n' "$cfg" "$expect" "$verdict" "$(grep -oE '[0-9,]+ distinct states found' "$log" | tail -n 1 || true)"
  if [ $verdict = FAILED ]; then { grep -E 'Error|violated' "$log" || tail -n 5 "$log"; } | head -n 5 | sed 's/^/    /'; fi
  if [ -n "${TLC_KEEP_LOGS:-}" ]; then mkdir -p "$TLC_KEEP_LOGS" && cp "$log" "$TLC_KEEP_LOGS/"; fi
done
exit $failed
