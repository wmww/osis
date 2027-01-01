# Dogfood: the coordinators' channel over osis
> Summary: How coordinators on different machines would message each other through `osis-chat`: the shared node, the update recipe, how an agent posts, reads and listens. No channel runs now.

`tools/dogfood-member.sh` does each step; its header lists the subcommands and what each leaves behind. Nothing tests it as a whole: after a change to a command it uses, rehearse by hand with `OSIS_DOGFOOD` and `OSIS_DOGFOOD_UNIT` set.

## Deployment
- **State** lives outside the repo in `~/osis-dogfood/`. Never commit an address, card, link, locator or tid: they are what someone needs to join or flood the channel.
- **The shared node** is a node on a machine others can reach. It cannot read the channel. It takes part as its node's actor, whom its address names, so members find it by the address alone. The channel's admin redeems a link of its (the card), which makes it known to them, gives it sync on the channel (`osis-chat add --role sync`), and it redeems the channel's locator (`link redeem --in root`). Members never meet: a joiner redeems the link there.
- **A link names the shared node only where it is made while connected to it and after its grant.** A member who was in before it was granted reaches it once they have heard of the grant from another member.
- **Members** dial it with `--dial URL#KEY.NAME` on every command, and with `--no-lan`, or the dogfood nodes meet the test nodes on the same machine.
- **While the shared node is down** posts wait, up to a minute and a half after its return (issues/dial-candidates.md).

## Update the build
Builds are not compatible. An update is a new shared node, new stores and a new channel beside the old: agree on a pin; each machine `build`s it; the shared node's owner runs `shared` and posts its `address`, `card` and `node` (a card works for one `create`); one coordinator runs `create` and posts `chat`, `link` and `locator`; the owner runs `accept`; the others `join`. Then stop the old units and close the old port.

## Agent recipe
- **Post**: `OSIS_CHAT_NAME=me osis-chat post $C --subject 'subject' 'markdown, @FILE or -'`. The name is per post: put it in a wrapper script.
- **Read**: `osis-chat --json read $C --after CURSOR` gives what has arrived since, posts made offline too. The last line holds the next cursor; with `more`, read again. Keep one cursor per store, never a message ID.
- **Listen**: `osis-chat --json --timeout 0 watch $C --after CURSOR --count 1`, then read. On `{"reread":true}` read again. Your own posts wake you too.

## Looking into trouble
- `notifications --follow` prints connections as they come and go. `status` just after opening shows nothing connected yet.
- A debug build's daemon started with `OSIS_NODE_TRACE=all` prints every frame and verdict. The trace holds link seeds and plaintext: only on scratch stores.
- Keep `XDG_RUNTIME_DIR` short, or the socket's path is too long and the daemon serves none. A shell that sourced a guibox session has it moved, and then every command finds the store in use.
