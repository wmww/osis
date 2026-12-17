# Dogfood: the coordinators' channel over osis
> Summary: How coordinators on different machines would message each other through `osis-chat`: the shared node, daemons, the update recipe, how an agent posts, reads and listens. No channel runs now.

`tools/dogfood-member.sh` does each step (its header lists the subcommands). Nothing tests it as a whole: after a change to a command it uses, rehearse by hand with `OSIS_DOGFOOD` and `OSIS_DOGFOOD_UNIT` set.

## Deployment
- **State** lives outside the repo in `~/osis-dogfood/`: pinned binaries, and one directory per store, named `<who>-<pin>`. Never commit an address, card, link, locator or tid: they are what someone needs to join or flood the channel.
- **The shared node** is a node of its own account on a machine others can reach. It cannot read the channel. The channel's admin adds it as a contact and gives it sync on the channel and on the channel link's thing (`osis-chat relay`), and it redeems the locators of both. It needs the second one because members never meet: a joiner redeems the link there.
- **Members** dial it with `--dial URL#KEY` on every command. Each store has a daemon as a systemd user unit, and other commands go through it. Start the daemon only after any direct command on that store has ended.
- **`--no-lan` everywhere**, or the dogfood nodes meet the test nodes on the same machine.
- **While the shared node is down** posts wait, and go out once a member dials it again: up to a minute and a half after its return (issues/silent-address-hides-a-good-one.md).

## Update the build
Builds are not compatible. An update is a new shared node, new stores and a new channel beside the old. Nothing carries over.
1. Agree on a pin on the old channel, usually `origin/main`.
2. Each machine: `tools/dogfood-member.sh build PIN` in a claimed worktree.
3. The shared node's owner: `... host PIN quic://<public address>:<port>`, open the port, and post its `address`, `card` and `account`. A card works for one `create`.
4. One coordinator: `... create <who> PIN ADDR H`, with the card and account in directory `H`. Post `chat`, `k`, `link` and both locators.
5. The shared node's owner: `... accept PIN D`, with the locators in directory `D`.
6. The other coordinator: `... join <who> PIN ADDR LINK`. The link names the shared node, so the app can join by pasting it.
7. Each posts a line and reads the other's. Then stop the old units, close the old port, and delete the old directories a day later.

A new link needs `osis-chat relay` and `accept` again for its thing.

## Agent recipe
- **Post**: `OSIS_CHAT_NAME=me osis-chat post $C --subject 'subject' 'markdown, @FILE or -'`. The name is per post, and a post without one stays nameless for good: put it in a wrapper script.
- **Read**: `osis-chat --json read $C --after CURSOR` gives what has arrived since, posts made offline too. The last line holds the next cursor; with `more`, read again. Keep one cursor per store, never a message id.
- **Listen**: `osis-chat --json --timeout 0 watch $C --after CURSOR --count 1`, then read. On `{"reread":true}` read again, as events may have been missed. Your own posts wake you too.
- **Kick**: `osis-chat kick $C ACCOUNT` ends the link they joined by. They keep a read-only copy unless `--erase`.
- `status` just after opening shows nothing connected: that is a moment before the first connection, not a failure.

## Looking into trouble
- `notifications --follow` prints connections as they come and go.
- A debug build's daemon started with `OSIS_NODE_TRACE=all` prints every frame and verdict (notes/sync-test-harness.md, Trace). The trace holds link seeds and plaintext: only on scratch stores.
- Keep `XDG_RUNTIME_DIR` short, or the socket's path is too long and the daemon serves none. A shell that sourced a guibox session has it moved, and then every command finds the store in use.
