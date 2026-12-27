# Terms
> Summary: The words to use, and nothing else: vision's, the few the project adds, and those of the apps and the API. Read before writing spec, notes, issues, comments or API docs.

vision/ defines the concepts, and its words are the words. spec/overview.md, Glossary lists what the spec adds, each defined once, where its rule lives. `tools/policy.py` refuses old words and says what to write instead (tools/old-words.toml; to read an old commit, look there).

## Vision's words
- **Thing**: whatever is synced, granted on and referred to. An **actor** is whoever may hold a role: a **thing actor**, a **key actor** or **the public**.
- An actor **has a role on** a thing: **sync**, **read**, **write** or **admin**. Say the role ("has write on it", "needs admin"). As kinds: a thing's **readers**, **writers** and **admins**.
- A thing contains **grants**. A grant is **made**, **raised**, **lowered** or **revoked**. An actor lowering or revoking its own is a **self-lower** or **self-revoke**. Who revokes is the **revoker**; whose grant went is a **revoked** admin, writer or reader. A **revoke** is the act; **remove** is for elements, references and aspects.
- **Mint admin**: a thing is **minted with admin X**. It is an admin like any other.
- **Node root**: the thing whose closure a node stores and syncs. A node is no person and no machine: one machine may run several.
- **Read key**, for short **key**: a thing's symmetric key. It is **derived** from the mint admin's, or **sealed** to the actors with read or above. Which one it is changes cost, never behaviour, and never shows in the API. A **sealing key** is the key pair derived from a thing actor's read key; one read key sealed to one actor is a **seal**, and a key is sealed *to* an actor.
- **Permissions unit**: an actor's grants and public sealing keys, open to whoever knows its tid.
- **Blind store**: a node with only sync on a thing keeps it **in a blind store**.
- **Fork**, its **sides**, a thing **pending** on one.
- **Reference**, strong or weak; **closure**; **commit**, **delta**, **edit**, **fire**; **history**, **accessible** or not; **purge**; **expiry**.

## What the project adds
- **Path**: vision's actor path, stated by a commit for each thing it writes. The **key hop** is its first grant, from the key actor that signs.
- **Author**: the thing a commit is **signed as**. A key actor signs.
- Who did it, each by its own word: a key's **rotator**, a link's **sharer**, a fire's **sender**, an app's **developer**. Who acts against the rules is a **hostile** writer, reader or peer.
- **Lowering**: a write lowering or revoking another actor's grant. Its **list** names the commits its writer had received (spec/validity.md §1.7).
- **Left out**: an actor whose keys lead back to an old key (spec/keys.md §6), nothing else. A seal that is only absent is **missing**.
- **Concurrent keys**: several current keys of one thing (spec/keys.md §4). Only things fork.
- **Record chain**: a thing's mint admin, that one's, and so on.
- **Valid**, **applied**: said of a commit or delta. **Accept** is a protocol step taking what is offered.
- **A violation of the strict model**: a known gap kept because closing it costs too much, filed as a low issue.
- **Locator**: a link holding no secret. What it **reaches** is defined with it (spec/links.md §5); elsewhere say who has what role on what.
- **Edge** is a graph's, in code and models alone.

## App words
Of the apps and libraries, not of core or the spec:
- **Account**: the identity nodes act as and others share with: an ordinary thing its nodes have roles on (notes/accounts.md). A node's root is one of the actors with a role on it.
- **Profile**: an account's face (a name, a picture): an ordinary thing the account administers, not public unless an app grants the public read on it. Reading it makes one a **contact** of the account.
- **Realm**: a place where users keep and share a body of things, by convention minted with it as mint admin; its **members** are the actors with a role on it. **Tag**: a collection pointing at things by strong references, administering nothing. **Home**: the user's realm, one per account (notes/tags.md).

## API words
The `osis` API has one word per concept (notes/api-design.md):
- A link's **thing**: the actor its **joiners** have their role through.
- **Public keys**: what a grant to a key actor needs, shown by the user; a grant to a thing needs its key records held (spec/permissions.md §2.4).
- A **client's thing** (`Client::thing`): the thing `add_client` mints, which the node acts as for the client in a **client session**. A **main session** (the node's unix socket) acts as **the node itself**.
- `act_as`, "the thing a handle acts as": a thing its writes' paths go through.

## Writing
- **Examples stay examples**: a story (a lost phone), an app (chat) or a named character (Alice) illustrates the point where it stands. Name a rule, model, test or section after the role (the revoker, a writer) or the arrangement ("a lowering to write").
- No time words for an untimed sequence of events: say "until X hears of Y".
- A renamed thing reads as if it had always been called so. But **where code still builds an old concept, keep its word until that changes**: a new word on it would hide it.
- A property is stated as what holds. A fact that makes it untrue means the property is the weaker one: state that one, with no list of limits beside it.
- The spec states properties ahead of its rules, never the build in a property (notes/principles.md, Properties, stated plainly).
- API docs state a cost only where it matters to the reader's choice, hedged and comparative, in what the reader can see (notes/api-design.md, Public docs).
