# Dogfood: the coordinators' channel over osis
> Summary: How coordinators on different machines would message each other through `osis-chat`: the shared node, daemons, the update recipe, how an agent posts, reads and listens. No channel runs now.

`tools/dogfood-member.sh` does each step (its header lists the subcommands). Nothing tests it as a whole: after a change to a command it uses, rehearse by hand with `OSIS_DOGFOOD` and `OSIS_DOGFOOD_UNIT` set.

## Deployment
- **State** lives outside the repo in `~/osis-dogfood/`: pinned binaries, and one directory per store, named `<who>-<pin>`. Never commit an address, card, link, locator or tid: they are what someone needs to join or flood the channel.
- **The shared node** is a node on a machine others can reach. It cannot read the channel. It takes part as its node's actor, whom its address names, so that members find it by the address alone. The channel's admin redeems a link of its (the card), which makes it known to them, gives it sync on the channel (`osis-chat add --role sync`), and it redeems the channel's locator (`link redeem --in root`). Members never meet: a joiner redeems the link there.
- **A link names the shared node only where it is made while connected to it and after its grant.** A member who was in before it was granted reaches it once they have heard of the grant from another member.
- **Members** dial it with `--dial URL#KEY.NAME` on every command. Each store has a daemon as a systemd user unit, and other commands go through it. Start the daemon only after any direct command on that store has ended.
- **`--no-lan` everywhere**, or the dogfood nodes meet the test nodes on the same machine.
- **While the shared node is down** posts wait, up to a minute and a half after its return (issues/silent-address-hides-a-good-one.md).

## Update the build
Builds are not compatible. An update is a new shared node, new stores and a new channel beside the old. Nothing carries over.
1. Agree on a pin on the old channel, usually `origin/main`.
2. Each machine: `tools/dogfood-member.sh build PIN` in a claimed worktree.
3. The shared node's owner: `... shared PIN quic://<public address>:<port>`, open the port, and post its `address`, `card` and `node`. A card works for one `create`.
4. One coordinator: `... create <who> PIN ADDR H`, with the card and node in directory `H`. Post `chat`, `link` and `locator`.
5. The shared node's owner: `... accept PIN D`, with the locator in directory `D`.
6. The other coordinator: `... join <who> PIN ADDR LINK`.
7. Each posts a line and reads the other's. Then stop the old units, close the old port, and delete the old directories a day later.


## Agent recipe
- **Post**: `OSIS_CHAT_NAME=me osis-chat post $C --subject 'subject' 'markdown, @FILE or -'`. The name is per post: put it in a wrapper script.
- **Read**: `osis-chat --json read $C --after CURSOR` gives what has arrived since, posts made offline too. The last line holds the next cursor; with `more`, read again. Keep one cursor per store, never a message ID.
- **Listen**: `osis-chat --json --timeout 0 watch $C --after CURSOR --count 1`, then read. On `{"reread":true}` read again. Your own posts wake you too.
- **Kick**: `osis-chat kick $C ACCOUNT` ends the link they joined by. They keep a read-only copy unless `--erase`.

## Looking into trouble
- `notifications --follow` prints connections as they come and go. `status` just after opening shows nothing connected: a moment before the first connection.
- A debug build's daemon started with `OSIS_NODE_TRACE=all` prints every frame and verdict. The trace holds link seeds and plaintext: only on scratch stores.
- Keep `XDG_RUNTIME_DIR` short, or the socket's path is too long and the daemon serves none. A shell that sourced a guibox session has it moved, and then every command finds the store in use.
