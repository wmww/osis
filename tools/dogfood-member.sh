#!/bin/sh
# One machine's side of a dogfood build update (notes/dogfood.md, Update the build).
#   tools/dogfood-member.sh build PIN                  in a claimed worktree: build osis and osis-chat at PIN into ~/osis-dogfood/bin/{osis,osis-chat}-SHORT
#   tools/dogfood-member.sh shared PIN LISTEN            the shared node: new store shared-SHORT, its node root (node) and a link to a thing of that (card), by which who redeems it can grant it, its daemon listening at LISTEN (quic://IP:PORT)
#   tools/dogfood-member.sh create NAME PIN ADDR SHARED  new own store NAME-SHORT dialing ADDR (URL#KEY.NAME): the shared node met by its card, a new channel, sync on it
#                                                      granted to the shared node, then its link and locator
#                                                      (SHARED: its shared-SHORT dir copied here, or card and node files)
#   tools/dogfood-member.sh accept PIN DIR             on the shared node: keep the channel in a blind store by redeeming
#                                                      its locator (DIR: the creator's NAME-SHORT dir copied here, or its locator file)
#   tools/dogfood-member.sh join NAME PIN ADDR LINK    new own store NAME-SHORT dialing ADDR, joined by LINK through the shared node
#   tools/dogfood-member.sh start NAME PIN             its daemon again after a stop (`systemctl --user stop UNIT`); NAME shared: the shared node
# Store dirs keep address, chat, link, locator, cursor (members) or card, node, address, listen (the shared node): never commit them.
# Every command runs with --no-lan: members reach the shared node by its address alone, and a node on
# the local network (another build's, a test's) is no one to meet.
# OSIS_DOGFOOD: the state directory (default ~/osis-dogfood); OSIS_DOGFOOD_UNIT: the user units' name prefix
# (default osis): a rehearsal sets both, so it touches neither the real state nor its units.
set -eu
DF="${OSIS_DOGFOOD:-$HOME/osis-dogfood}"
U="${OSIS_DOGFOOD_UNIT:-osis}"
cmd=$1; shift
short() { git rev-parse --short=9 "$1"; }
need() { [ -x "$1" ] || { echo "no $1: run build first" >&2; exit 1; }; }
fresh() { [ -e "$1" ] && { echo "$1 exists" >&2; exit 1; }; mkdir -m 700 "$1"; }
# the daemon starts only after every direct command on the store has ended, and returns once it
# takes clients (its socket line): a command run before would open the store itself and stop it
daemon() {
	t=$(date +%s)
	systemd-run --user --unit "$1" "$2" --no-lan -s "$3/store" --dial "$4" serve >/dev/null
	i=0
	until journalctl --user -u "$1" --since "@$t" -o cat | grep -q '\.sock$'; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || { echo "$1 takes no clients yet: journalctl --user -u $1" >&2; exit 1; }
		sleep 1
	done
	echo "post through it: $5 -s $3/store post $(cat "$3/chat" 2>/dev/null || echo CHAT) TEXT" >&2
}
shared_daemon() { systemd-run --user --unit "$U-dogfood-shared-$1" "$2" --no-lan -s "$3/store" serve --listen "$(cat "$3/listen")" >/dev/null; }
# the cursor of an `osis-chat read` (empty for an empty chat)
cursor() { tail -n 1 | sed -n 's/.*"cursor":"\([^"]*\)".*/\1/p'; }
case $cmd in
build)
	pin=$1
	# it detaches HEAD: never in the main checkout
	[ "$(git rev-parse --git-dir)" != "$(git rev-parse --git-common-dir)" ] || { echo "build only in a claimed worktree (wt claim)" >&2; exit 1; }
	git checkout -q --detach "$pin"
	cargo build -p osis-cli -p osis-chat-cli --bins
	mkdir -p "$DF/bin"
	cp target/debug/osis "$DF/bin/osis-$(short "$pin")"
	cp target/debug/osis-chat "$DF/bin/osis-chat-$(short "$pin")"
	echo "$DF/bin/osis-$(short "$pin")"
	;;
shared)
	pin=$1 listen=$2; s=$(short "$pin"); bin="$DF/bin/osis-$s"; dir="$DF/shared-$s"
	need "$bin"; fresh "$dir"
	printf %s "$listen" > "$dir/listen"
	"$bin" --no-lan -s "$dir/store" init >/dev/null
	"$bin" --no-lan -s "$dir/store" whoami | awk '$1 == "node" { print $2 }' > "$dir/node"
	# as its node root, whom its address names: members find it by that alone
	t=$("$bin" --no-lan -s "$dir/store" create --admin node dogfood:card.0 true)
	"$bin" --no-lan -s "$dir/store" link make "$t" read --single-use > "$dir/card"
	t=$(date +%s)
	shared_daemon "$s" "$bin" "$dir"
	# its first line is the address, once it listens (this run's: the unit's journal outlives it)
	i=0
	until journalctl --user -u "$U-dogfood-shared-$s" --since "@$t" -o cat | grep -m1 '#' > "$dir/address"; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || { echo "no address yet: journalctl --user -u $U-dogfood-shared-$s" >&2; exit 1; }
		sleep 1
	done
	echo "$dir"
	;;
create)
	name=$1 pin=$2 addr=$3 shared=$4; s=$(short "$pin"); bin="$DF/bin/osis-$s"; chat="$DF/bin/osis-chat-$s"; dir="$DF/$name-$s"
	need "$bin"; fresh "$dir"
	printf %s "$addr" > "$dir/address"
	o() { "$bin" --no-lan -s "$dir/store" --dial "$addr" --timeout 60s "$@"; }
	c() { "$chat" --no-lan -s "$dir/store" --dial "$addr" --timeout 60s "$@"; }
	o init >/dev/null
	# the shared node known here, so that it can be granted
	x=$(o link redeem "$(cat "$shared/card")")
	o grants "$x" | grep -q "$(cat "$shared/node") admin" || { echo "the card is not the shared node's" >&2; exit 1; }
	c create --name channel > "$dir/chat"
	t=$(cat "$dir/chat")
	# written now; exit 6 (not delivered) until the shared node holds the channel (`accept`)
	"$chat" --no-lan -s "$dir/store" --dial "$addr" --timeout 5s add "$t" "$(cat "$shared/node")" --role sync >/dev/null || [ $? -eq 6 ]
	c --json read "$t" | cursor > "$dir/cursor"
	daemon "$U-$name-$s" "$bin" "$dir" "$addr" "$chat"
	# made while the shared node is connected (it shares the card's thing) and granted: else they do not name it
	o sync --thing "$x"
	t=$(cat "$dir/chat")
	c link "$t" > "$dir/link"
	o link locator "$t" > "$dir/locator"
	echo "$dir"
	;;
accept)
	pin=$1 from=$2; s=$(short "$pin"); bin="$DF/bin/osis-$s"; dir="$DF/shared-$s"
	# through the shared node's daemon: redeeming the locator holds it, kept in a blind store by the
	# sync granted its node root (the creator's daemon dials the shared node)
	"$bin" --no-lan -s "$dir/store" --timeout 60s link redeem --in node "$(cat "$from/locator")" >/dev/null
	"$bin" --no-lan -s "$dir/store" status
	;;
join)
	name=$1 pin=$2 addr=$3 link=$4; s=$(short "$pin"); bin="$DF/bin/osis-$s"; chat="$DF/bin/osis-chat-$s"; dir="$DF/$name-$s"
	need "$bin"; fresh "$dir"
	printf %s "$addr" > "$dir/address"
	o() { "$bin" --no-lan -s "$dir/store" --dial "$addr" --timeout 120s "$@"; }
	c() { "$chat" --no-lan -s "$dir/store" --dial "$addr" --timeout 120s "$@"; }
	o init >/dev/null
	c join "$link" > "$dir/chat"
	c --json read "$(cat "$dir/chat")" | cursor > "$dir/cursor"
	daemon "$U-$name-$s" "$bin" "$dir" "$addr" "$chat"
	echo "$dir"
	;;
start)
	name=$1 pin=$2; s=$(short "$pin"); bin="$DF/bin/osis-$s"; chat="$DF/bin/osis-chat-$s"; dir="$DF/$name-$s"
	need "$bin"; [ -d "$dir" ] || { echo "no $dir" >&2; exit 1; }
	if [ "$name" = shared ]; then shared_daemon "$s" "$bin" "$dir"; else daemon "$U-$name-$s" "$bin" "$dir" "$(cat "$dir/address")" "$chat"; fi
	;;
*) echo "usage: see the header" >&2; exit 2 ;;
esac
