# Terms
> Summary: How to use osis's words: words never to use and why, API and app words the spec does not define. Read before writing spec, notes, issues, comments or API docs.

Each spec term is defined once, where its rule lives; spec/overview.md, Glossary indexes them. This note says only how to use them. Old words still in the repo, with what removing each takes, and those gone: issues/deprecated-terms.md. `tools/policy.py` (`dead_words`) refuses the removed words.

## Usage
- **Thing**: say "thing" wherever any thing will do. A role is **on a thing**.
- **Holder** is relative to what the role is on: no thing is "a holder" by nature.
- **Right**: none. Where a role is meant, name the role ("holds write", "the role to rotate"), never "rights" or "the right to" an act; for purging, say who **may purge** (spec/history.md §2).
- **Mint admin**: a thing is **minted with admin X**; say that. Never *made under X*, *created under X*, *under X*, "parent" or "child": the positional picture holds nowhere else, and what holds a thing (strong references) is another matter. Nothing *makes* a thing; an account **admins** a thing. The mint admin is an ordinary admin: nothing an app can observe treats it specially.
- **Who did it**, each by its own word, never one word for all: an epoch's **rotator**, a link's **sharer**, a fire's **sender**, a commit's **author**, an app's **developer**.
- **Derived epoch**, **random epoch**: internal, never in the `osis` API or its docs: which one a thing has changes cost, never behaviour. Never "dependent" or "independent" thing, or "promotion".
- **Concurrent epochs**: current epochs of one role none of which supersedes another, made by concurrent rotations (spec/keys.md §1). Never "fork": a fork is of a thing.
- **Left out** is a rotation's record of a holder it boxed nothing; **overlooked** is a holder whose grant and an epoch's rotation were each made without the other. Never "left out" for the latter.
- **Actor**: a trait a thing has or lacks (the actor aspect), never a part played in a commit: what a commit acts through is its path. Never "actor" for a holder (say holder) or for the thing whose keys or secrets are meant (say thing).
- **Key**: a value, never a thing: it has no tid or aspects, and nothing is sealed to it. An admin key is one admin among the others. No key is a "recovery key" (issues/recovery-design.md).
- **Signed as**: a key signs, a thing is signed as: the commit's **author** (the header field `author`). Never "signer".
- **Key hop**: a grant like any; say so rather than treating it as special.
- **Path**: what a commit states per thing it writes; vision names it by a retired word (issues/vision-inconsistencies.md).
- **Grant**: never "edge" for a grant, a grant write or a departure (not a word for a permission). **Edge** only for a graph's, where code or a model treats things as nodes: never in the spec or the API.
- **May-grant** has no levels: a lower level is an arrangement (a thing holding the lower role with the flag).
- **Lowering** is read at the write's own `ts`: a write putting a later `until` on an admin grant gives admin then, so it is a grant, never a lowering, and has no name of its own (spec/validity.md §1.1).
- **Removed admin** (or writer, holder, key), never "thief", "stolen" node or key, "theft", "attacker", "accomplice" or "ex-admin": osis has admin removal, not theft; why a holder was removed is outside the model. A party acting against the rules is a **hostile** writer, reader or peer by what it does, never "malicious". `tools/policy.py` refuses these but "attacker", which keeps the forensic attack's sense (a party reading a node's storage, notes/test-security.md).
- **Examples stay examples**: a story (a lost phone), an app (chat, a calendar) or a named character (Alice, Mallory) illustrates the point where it stands. Never name a rule, model world, test or section after one, nor reuse a character across files as a role: name the role (H the remover, W a writer, R a reader) or the arrangement ("a lowering to write with the flag", never "kiosk").
- **Node**: never "device" (one machine may run many nodes; "device" is the machine).
- **Node thing**: the one thing a node signs as, holds roles as and holds its strongs from (spec/sync-set.md §1); vision names it otherwise (issues/vision-inconsistencies.md, A node's role).
- **Accept**: a protocol step taking what is offered. A commit is **valid** or **applied**, never "accepted". A known gap kept because fixing it costs too much is **a violation of the strict model**, filed as a low issue: never an "accepted" leak, limit or loss.
- No **team**: for an example say "an organization" or "a shared space"; for the concept, a holder or a realm.
- **Chain**: grants by which one thing reads another through holders. Never a chain of mint admins (say "record chain") nor a commit's path.
- **List** of a lowering: the commits it names as received. Never "frontier": a snapshot has `Frontiers`.
- **Entry** is a store's alone: never for a claim; no "claim set".
- **Fork**: two lowerings each cutting the other off (spec/validity.md §5); a node is on a **side** of it. An **open fork** is one whose side would change the node's reading. Never "dispute" or "fight".
- **Blind store**: a node holding a thing with the sync secret only keeps it **in a blind store** (spec/sync.md §3); a node doing so is, by that, a blind store of it. Never "kept unread" or "keeper". "Unread" alone keeps its plain sense (an unread unit, `Unread`).
- **Holders** are things (an actor), keys and the public: never a "group" as a holder or "a group's members". A thing others hold roles through is a thing; say how they hold it.
- **Locator**: it grants the public nothing. Its **reaches** is the one defined sense of "reach"; otherwise the plain verb, never a role or a relation between things (say what holds what).

## App words
Words of the apps and libraries, not of core or the spec:
- **Account**: the identity nodes act as and others share with: an ordinary thing its nodes hold roles on, set up by a library (notes/accounts.md); core has no concept of it. A node's **node thing** is among its members.
- **Profile**: an account's face (a name, a picture): an ordinary thing the account administers, not public unless an app grants the public read on it. Reading it makes one a **contact** of the account (notes/keys-holders.md).
- **Realm**: a place where users keep and share a body of things, by convention minted with it as mint admin. **Tag**: a collection pointing at things by strong references, administering nothing. **Home**: the user's realm, one per account. The lines between them are conventions apps follow (notes/realms.md).

## API words
The `osis` API's names for the concepts (notes/api-design.md: one word per concept):
- A thing holding a role is a **holder**; the API names it as a thing: `Holder::thing`, `HolderKind::Thing` (any thing but a link's thing, a key or the public), `LinkId::thing`.
- A link's **thing** K: the thing a link's joiners hold through, an actor.
- **Keys** (`Osis::keys`, `Keys`): a thing's public keys, which a grant to it needs; `Osis::grant` to a thing whose keys the node lacks is `Error::UnknownKeys` (notes/keys-holders.md). Never "keys of its own".
- A **client's thing** (`Client::thing`): the thing `add_client` mints, which the node acts as for the client in a **client session**; a **main session** (the node's unix socket) acts as **the node itself**.
- `act_as`, "the thing a handle acts as": a thing its writes' paths go through; the docs say "thing".

## Writing about them
- No time words for an untimed sequence of events ("a short window"): osis orderings are not time-bounded; say "until X hears of Y".
- A rename reads as if the text was written that way: no aliases, no "formerly X", no "(was Y)".
- **Never call an old concept by a new name**: where code still builds an old concept, keep its word until the change lands.
- No **Limit** items, in the spec or anywhere: a fact that makes a stated property untrue means the property is the weaker one, so state that; a fact that contradicts nothing is stated plainly as what holds, or dropped where it is nobody's concern.
- The spec states properties ahead of its rules, never the build in a property (notes/principles.md, Properties, stated plainly).
- API docs state a cost only where it matters to the reader's choice, hedged and comparative, in what the reader can see (notes/api-design.md, Public docs).
