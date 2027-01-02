# Client port: the API over a connection
> Summary: Using the `osis` API from another process or machine: who a session acts as, the wire choices, clients' actors, the unix socket, rejected designs. Code: `core/osis/src/port/`, `core/osis/src/thin.rs`.

A **client** is anything using the client protocol. A **thin client** is one that is no node: it holds no keys or store and signs nothing. A handle is a node with a store or a thin client of one node, never both. The wire rules are spec/wire.md §11.2 and spec/sync-transport.md §6. What is left to build: issues/clients.md.

**Principle: one API, wherever the data is.** API requests and encrypted sync share one transport and one connection, and a remote call gives what the local call would. Nothing is faked: what cannot be done from here fails.

A row of the protocol is one API call, run on the session's handle, with each type encoded by one `codec::Form` on both sides. To add a row: a line in `serve::row` and the method's own thin-client branch. It serves main sessions only, unless `method::for_client` lists it.

## 0. Who acts
- **A main session is the node.** A process of the daemon's user on its unix socket acts as the node itself. That is default policy, not a rule of the model.
- **A client session** holds a bearer secret and acts as its client's actor, whose roles decide every read and write.
- A commit from either is made by the node: a client's as its actor, whose keys the node has.

## 1. Handle
A thin client's every call goes to its node. With the node down a call fails `Network` at once: there are no stale reads.
- **It stands on an in-memory scratch node** that no call reads. It carries the connection and runs the watches.
- **Watches** (`port::client::Far`): a client's watch has one at the node (`port::Served`) that reads the same rows, and keeps its answers, so its calls read with no request. The node follows each row by itself. It reads those that something moved again, all by one view, and pushes what differs in one Notify: a view and what moved by it are taken together (`Reads::moved_of`), so a row not read again answers there as it did. A row read for the first time is a request, answered with what else moved since; if something did, the client's closure runs again. So a reading is of one moment here too.
- **Trust**: a thin client verifies nothing. Connect only to a node you trust for everything you read there.
- **The node's own state**, not a thing's: links, forks, addresses, whom it knows. A client session is told `Permission` on the node root for these, and a main session has all of it.
- **A stream** (`PIECE`) is read a piece at a time, each by the name of the value it began with, so one replaced meanwhile fails what is left and is never read half old, half new.
- **Every node on a network serves its own user's programs** at a socket named by its store (`Login::Store`), with no option: there is no boundary within a user, who could as well open the files.

## 2. Wire
Every row, with the forms of what it takes and gives: spec/wire.md §11.2. Here is why they are so.
- **Typing is the client's.** Values cross untyped, and the client checks a write against its schema before sending. What of its schema the write's aspects need goes with it, as the node writes by it (a counter is no number, a text no string), and keeps none.
- **Subscriptions as pushes**: where a push does not fit, the subscription lapses, the client subscribes again and asks for each row by itself. The node keeps a digest of each answer told, never the answer.
- **Writes** carry a nonce, numbered under the handle's lock as each is sent, so threads sharing a handle never send out of order.
- **Commits**: a page is cut to what one reply carries. A client's actor gets only the parts it may read.
- **The row that waits** (`redeem`) is a subscription, never a call: the port serves everyone and must not block.
- **One worker per node** serves every connection, so a slow call delays the others. Workers per connection would not shorten the worst stall, as a write holds the engine for its whole commit. A request never runs under the handle's lock: it would deadlock on re-entry.

## 3. Clients' actors
Whoever makes a client mints a thing for it, held by another that the node writes, gives it an actor, and writes that with a hash of the client's secret in `clients^.0` on the node root (`core::CLIENTS`). An entry counts only while its thing is here, not destroyed, and has that actor. That entry stays there, read by no other node (issues/settings.md). The thing behind the actor never shows in the API.
- **An ordinary actor.** The node has its keys only by its role on the thing behind it, so a node revoked from the account stops acting as it by the ordinary rules, and the actor keeps its grants.
- **One rule**: every request and every send checks the client's entry, and every row runs on `Osis::act_as(actor)`. No scope or role is cached. `act_as` is crate-private, as sharing, sync and process-wide calls do not honour it yet (issues/clients.md).
- **What it may not read is `UnknownThing`**, exactly like an unknown tid. A new `Reader` method must add its own hidden check: a gate on `Reader` alone has leaked reads.
- **Writes are judged as built** (`check_confined`), not by the call that recorded them. A client creates nothing with its own actor as mint admin, as that goes with it. A client writes no blob link: one to a hidden value would send that blob to readers of what it writes.
- **Only the client's node can enforce this.** Other nodes judge a commit by its author, and this node could write as others. What a client wrote in time stays valid after its roles are lowered, as anybody's.
- **Kept copy** (spec/keys.md §13): a client reads it where its actor is one that the copy hangs on, or where it reads the thing behind such an actor (`State::copy_readable_by`). So a client that is let in there later reads what the actor once read: a fault, issues/a-client-reads-copies-from-before-it-came.md.
- **A revert** needs the client's roles on all that is touched.
- **Status** of everything counts for a client only what it may read, and as connected only the connections that are a source of that.
- **Ending a client**: an ended session gets no answer and hears nothing more. It ends with its entry, or with its thing destroyed, each one commit.
- **No call blocks for ever**: a stall timer runs on the oldest call with no reply bytes.

## 5. Transport adequacy
- TLS to the node's key is enough for plaintext, and the bearer secret travels inside it. The client's own transport key is fresh each time and links nothing.
- The node sees everything a client does. One connection that both syncs and queries shows an observer by timing which units a client reads.
- **Unix socket**: no TLS; the kernel says who the peer is. Only `Peer::Unix` makes a main session, never an equal key, since any transport could report one.
- **Path sockets only**, never Linux's abstract namespace: it ignores file modes and mount namespaces. The directory is made private and checked.
- A `unix://` address published by a peer is never dialed, so nobody can point the sync driver at a local socket.

## 6. Reconnect
**`Error::OutcomeUnknown`**: the write may have applied. Read, and repeat if it is absent. A resend is marked as one, else a forgotten session would make an old nonce look new.

## Rejected
- **A separate socket or program**: two transports, two logins, two lifecycles. **A message kind per method**: every new method would change the wire.
- **Signed capability tokens**: a second signature format and a revocation list.
- **Commits signed by the client**: it signs a header it cannot check without the node's code.
- **Scope lists kept by the node**: a request would carry the node's full power. Acting as the client's actor makes the engine's role check the one bound.
- **Thin nodes by default**: a node of an account can administer it, so a limited one needs another threat model.
