# Client port: the API over a connection
> Summary: Using the `osis` API from another process or machine: who a session acts as, which node answers a call, the wire choices, clients' things, the unix socket, moving a sync unit between nodes, rejected designs. Code: `core/osis/src/port/`, `core/osis/src/sources.rs`.

A **client** is anything using the client protocol. A **thin client** is one that is no node: it holds no keys or store and signs nothing. A node may be a client too. The wire rules are spec/wire.md §11.2 and spec/sync-transport.md §6. What is left to build: issues/cli-proxy.md.

**Principle: one API, wherever the data is.** API requests and encrypted sync share one transport and one connection, and a remote call gives what the local call would. Nothing is faked: what cannot be done from here fails.

A row of the protocol is one API call, run on the session's handle, with each type encoded by one `codec::Form` on both sides. To add a row: a line in `serve::row` and the method's own source branch. It serves main sessions only, unless `method::for_client` lists it.

## 0. Who acts
- **A main session is the node.** A process of the daemon's user on its unix socket acts as the node itself. That is default policy, not a rule of the model.
- **A client session** holds a bearer secret and acts as its client's thing, whose roles decide every read and write.
- A commit from either is signed by the node. A client's thing is on the commit's path.

## 1. Handle: sources
Each call resolves its thing to `Source::Local` or `Source::Node(connection)`. A `Write` touches one source.
- **Per process**, not per thing: peers, clients, keys, links, forks, policies. A client session gets `Unsupported` for these.
- **Never through a socket**, since they need this process to be the node: `read(|r| ..)`, `listen`, `connect_node`, `set_source`, `edit_text`, `keep_alive`, opening or making a store, pairing.
- **Watches**: remote and local callbacks run on one thread, in order of arrival.
- **Errors**: one `Error` enum on both sides. A transport failure is `Network` from every call; no read answers a default.

## 2. Wire
- **Typing is the client's.** Values cross untyped, and the client checks a write against its schema before sending.
- **Reply allowance**: the client says how large a reply it takes, and a larger value is `TooLarge`.
- **Subscriptions as pushes**: where a push does not fit, the watch is told `TooLarge`, or the subscription lapses and the client subscribes again. A subscription is never live at one side only.
- **Memory per connection is bounded**: a value subscription keeps a digest of the last value, never the value.
- **Writes** carry a nonce, numbered under the handle's lock as each is sent, so threads sharing a handle never send out of order.
- **Commits**: a page is cut to what one reply carries. A client's thing gets only the parts it may read.
- **Backlinks**: a page that reads as last sent sends nothing, since what woke it may be hidden from the client.
- **Rows that wait** (`wait_synced`, `redeem`) are subscriptions, never calls: the port serves everyone and must not block. They take no timeout; dropping the future ends them.
- **Decoder limits**: `MAX_WRITE_OPS`.
- **One worker per node** serves every connection, so a slow call delays the others. Workers per connection would not shorten the worst stall, as a write holds the engine for its whole commit. A request never runs under the handle's lock: it would deadlock on re-entry.

## 3. Clients' things
`add_client(admin, until)` mints a thing for the client, with the account as mint admin, and records it with a hash of its secret in `clients^.0` on the node thing. That entry stays there, read by no other node: it makes the node sign as itself for the thing named, so another node writing one could sign as this node (issues/settings.md).
- **An ordinary thing.** The node administers it through the account, so a node removed from the account stops acting as it by the ordinary rules, and the thing keeps its grants.
- **One rule**: every request and every send checks the client's entry, and every row runs on `Osis::act_as(thing)`. No scope or role is cached. `act_as` is crate-private, because sharing, sync and process-wide calls do not honour it yet (issues/act-as-several.md).
- **What it may not read is `UnknownThing`**, exactly like an unknown tid. Any other answer would tell that the thing exists. A new `Reader` method must add its own hidden check: a gate on `Reader` alone has leaked reads.
- **Writes are judged as built** (`check_confined`), not by the call that recorded them. A created thing's mint admin must be a thing the client's thing writes. A client writes no blob link: one to a hidden value would send that blob to readers of what it writes.
- **Only the client's node can enforce this.** Other nodes judge the node's own roles. So what a client wrote stays valid after its roles are lowered.
- **Kept copy** (spec/keys.md §16): readable through a holder the copy hangs on, or with a role on both its mint admin and such a holder. A mere reader of a holder reads no copy, else later readers would get what the holder once held.
- **Revert and undo** need the client's thing's roles on all that is touched. They are refused rather than done in part. Undo is shared by all of a client's connections.
- **Status** shows a client's thing only what it may read, and as connected only the connections that are a source of that.
- **Ending a client**: an ended session gets no answer and hears nothing more. `remove_client` may be called again after a crash.
- **No call blocks for ever**: a stall timer runs on the oldest call with no reply bytes.

## 5. Transport adequacy
- TLS to the node's key is enough for plaintext, and the bearer secret travels inside it. The client's own transport key is fresh each time and links nothing.
- The node sees everything a client does. An observer sees sizes and timing. One connection that both syncs and queries shows by timing which units a client reads.
- **Unix socket**: no TLS; the kernel says who the peer is. Only `Peer::Unix` makes a main session, never an equal key, since any transport could report one. Any process of the user is the node: there is no security boundary within a user.
- **Path sockets only**, never Linux's abstract namespace: it ignores file modes and mount namespaces. The directory is made private and checked.
- A `unix://` address published by a peer is never dialed, so nobody can point the sync driver at a local socket.

## 6. Mixing per sync unit
- **Moving**: `db.set_source(t, Source)` moves a thing and what it holds. Sources persist without any secret; `connect_node` brings the credentials after each open.
- **Offline**: a call on a thing sourced at a node that is down fails `Network` at once. There are no stale reads.
- **A thin client** stands on an in-memory scratch node that no call reads. It carries the connections and runs the watches.
- **One API type**: a separate client crate would duplicate the surface. A build without a store is not built.

## 8. Design details

### Sources
- **The rule** (`sources::decide`): a thing in a unit sourced at another node goes to that node, connected or not. Anything else is read here. A thin client asks its nodes in order for the first that knows the thing. Decided per call, with no cache.
- **Split**: a thing sourced at a node may also be held by a unit that syncs here. It reads at its source, and writes are refused naming both units, as a write through the source may never reach the other unit. It has to be a state checked at each write, because another writer can add such a reference at any time.
- **Hand-off**: moving away answers at once. Moving back syncs the unit here while still reading at its node, and answers once caught up (`Engine::caught_up`). Rejected: judging that by `wait_synced`, which never ends while any possible holder is away.
- A move ends each watch whose source changes with one `Err(Network)`: watch again.
- **Catching up**: a client's thing finds a thing on its way home unknown, so it reads nothing stale.
- **Sharing calls** on a thing sourced elsewhere are `Unsupported`: run here they would write to a copy that does not sync.
- **The worker never waits on another node**, else one silent connection would stall every client for minutes. So a main-session call on a thing sourced elsewhere is `Unsupported` through a daemon.
- **Trust**: a thin client verifies nothing. The first of its nodes to say it knows a thing answers for it, and each node asked learns the tid. Connect only to nodes you trust for everything you do not hold.

### Reconnect
- **`Error::OutcomeUnknown`**: the write may have applied. Read, and repeat if it is absent.
- A resend is marked as one, else a forgotten session would make an old nonce look new.

## Rejected
- **A separate socket or program**: two transports, two logins, two lifecycles.
- **A message kind per method**: every new method would change the wire.
- **Signed capability tokens**: a second signature format and a removal list.
- **Commits signed by the client**: it signs a header it cannot check without the node's code.
- **Scope lists kept by the node**: two mechanisms for one thing, and a request would carry the node's full power. Acting as the client's thing makes the engine's role check the one bound.
- **Thin nodes by default**: a node of an account can administer it, so a limited one needs another threat model.
- **A thing with its own key per client**: the node would sign by a second key, and the record could name no admin.
- **Values typed by the node**: typing is a view of data.
