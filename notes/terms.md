# Terms
> Summary: The words to use, and nothing else: vision's, the few the project adds, and those of the apps and the API. Read before writing spec, notes, issues, comments or API docs.

vision/ defines the concepts, and its words are the words. spec/overview.md, Glossary lists what the spec adds, each defined once, where its rule lives. `tools/policy.py` refuses old words and says what to write instead (tools/old-words.toml; to read an old commit, look there).

## Vision's words
- **Thing**: whatever is synced, granted on and referred to. An **actor** is whoever may hold a role: no thing, but an identity that acts by keys and shows nothing else. An **owned** one is the actor of a thing (**its actor**), as whom those with a role on the thing act; a **freestanding** one has nothing behind it: a node's own, a link's, **the public**. Those are **behind** the actor.
- An actor **has a role on** a thing: **sync**, **read**, **write** or **admin**. Say the role ("has write on it", "needs admin"). As kinds: a thing's **readers**, **writers** and **admins**.
- A thing contains **grants**. A grant is **made**, **raised**, **lowered** or **revoked**. An actor lowering or revoking its own is a **self-lower** or **self-revoke**. Who revokes is the **revoker**; whose grant went is a **revoked** admin, writer or reader. A **revoke** is the act; **remove** is for elements, references and aspects.
- **Mint admin**: a thing is **minted with admin X**. It is an admin like any other.
- **Node root**: the thing whose closure a node stores and syncs, minted with the **node's actor**. A node is no person and no machine: one machine may run several.
- **Data key**, for short **key**: a thing's symmetric key. It is **derived** from its mint admin's read key, or **sealed** to the actors with read or above. Which one it is changes cost, never behaviour, and never shows in the API. One data key sealed to one actor is a **seal**, and a key is sealed *to* an actor.
- **Blind store**: a node with only sync on a thing keeps it **in a blind store**.
- **Fork**, its **sides**, a thing **pending** on one.
- **Reference**, strong or weak; **closure**; **commit**, **delta**, **edit**, **fire**; **history**, **accessible** or not; **purge**; **expiry**.

## What the project adds
- **Key set**: an actor's keys, one for each **level**: admin, write and read. Each is an **acting key**.
- **Succession**: what an actor signs to replace keys of its own; no commit. An **admin** succession replaces all its keys, a **write** one those for write and read, a **read** one that for read alone. An actor's keys are **replaced**; a thing's data key is **rotated**. What an actor shows of itself is its **key unit**: its record and its successions.
- **Seed**: what an actor's key is made of, kept on the thing behind the actor, sealed to those with the role of its level there.
- **Author**: the actor a commit is by. It is **signed** with a key of that actor. Its **inner author** is who wrote it one step behind the author: the actor by which the writer has its role on the thing whose actor the author is, told to those with a role there alone (spec/actors.md §6). A commit is **authored** where a node takes it to be its author's, and **hidden** where not.
- **Word**: what a role commit says for a commit against a lowering or a succession. A **vouch** is a role commit that holds words and nothing else.
- **Node name**: what a node goes by as one of its actors, in dial entries, links and addresses (spec/sync-opens.md §2).
- Who did it, each by its own word: a key's **rotator**, a link's **sharer**, a fire's **sender**, an app's **developer**. Who acts against the rules is a **hostile** writer, reader or peer.
- **Lowering**: a write lowering or revoking another actor's grant. Its **list** names the commits its writer had received (spec/validity.md §1.7).
- A seal that is only absent is **missing**.
- **Concurrent keys**: several current keys of one thing (spec/keys.md §4). Only things fork.
- **Valid**, **applied**: said of a commit or delta. **Accept** is a protocol step taking what is offered.
- **A violation of the strict model**: a known gap kept because closing it costs too much, filed as a low issue.
- **Locator**: a link holding no secret. What it **reaches** is defined with it (spec/links.md §5); elsewhere say who has what role on what.
- **Edge** is a graph's, in code and models alone.

## App words
Of the apps and libraries, not of core or the spec:
- **Account**: the thing a person's nodes have roles on, with its **actor**, whom others share with and see, and its **home** (notes/accounts.md). To others a person is the actor: never hand out the account.
- **Profile**: an account's face (a name, a picture): an ordinary thing its actor administers, not public unless an app grants the public read on it. Reading it makes one a **contact** of the account.
- **Realm**: a place where users keep and share a body of things, a thing with an actor and a home; its **members** are the actors with a role on its thing. An account is one. **Home**: the thing that holds what is made in a realm, minted with its actor. **Tag**: a collection pointing at things by strong references, administering nothing (notes/tags.md).

## API words
The `osis` API has one word per concept (notes/api-design.md, The statements):
- A link is **kept on** a thing, whose readers may list it and hand it on; its **joiners** each have a grant of their own. What is redeemed is **held from** a thing: the one whose `holds.0` holds it.
- **Known**: an actor whose key unit is held here, without which it is granted nothing (spec/permissions.md §2.4).
- A **client's actor** (`Client::actor`): whom the node acts as for the client in a **client session**. A **main session** (the node's unix socket) acts as **the node itself**.
- `act_as`: the actor a write is by.

## Writing
- **Examples stay examples**: a story (a lost phone), an app (chat) or a named character (Alice) illustrates the point where it stands. Name a rule, model, test or section after the role (the revoker, a writer) or the arrangement ("a lowering to write").
- No time words for an untimed sequence of events: say "until X hears of Y".
- A renamed thing reads as if it had always been called so. But **where code still builds an old concept, keep its word until that changes**: a new word on it would hide it.
- A property is stated as what holds. A fact that makes it untrue means the property is the weaker one: state that one, with no list of limits beside it.
- The spec states properties ahead of its rules, never the build in a property (notes/principles.md, Properties, stated plainly).
- API docs state a cost only where it matters to the reader's choice, hedged and comparative, in what the reader can see (notes/api-design.md, Public docs).
