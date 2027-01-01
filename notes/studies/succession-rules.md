# Simpler rules for successions, words and leaves
> Summary: Why spec/actors.md §2 to §5 and the leaves of spec/validity.md are as they are: what each rule settles, a week's work beside a rival, what the hostile side can do, what was modelled, what is not.

The rules: spec/actors.md §2 to §5, §8; spec/validity.md §1.3, §1.4, §1.8. Three ideas carry them.
- **A node goes by what its ends came of.** Each pick is made at one set, whatever was picked at another, and a commit is asked only about what replaced the last keys it has. So nothing is asked of how lines come together.
- **What came in time counts until the succession is answered.** The answer is a taking as any: one that rests on what it takes falls, and one that would take down who revoked its author is a fork, in which who had read the thing stays where it was. No second reading is kept for it.
- **A leave is a lowering by oneself**, with a list.

## A week's work beside a rival
Ann and Ben replace F's keys apart, A then B. Cat writes with B's keys for a week. D joins both.
- **Who had the week's work before D**: it counts, with no word, as D replaced the set it has a key of.
- **Who comes new** needs one word against D for all of it, as for any old work.
- **Old work, by the first keys**, is asked about A and about B, at every node. Who went by one alone says its words against the other when D comes. Lost is what came between the two dates and whose writer is out.
- **Ben is out**: D puts B out. The week's work is hidden from D on, also where it had come in time, until somebody behind F says that Cat is in. What Ben alone wrote falls. This is the price of not letting in what a hostile rival wrote, if it shares its key.
- **Before D**, who meets A and B at once asks a key of both. A writer beside both signs with two keys.

## The read key alone
It is a read succession: one that gives again the write key it is signed with. A commit by that key is of the new set too, so nothing is asked of it and no word is due when readers change. Beside it, who has an old write key makes a rival as beside any write succession: who had the honest one stays, who comes new sees two ends, and nothing signed by the old key counts, once a succession that replaced it is on the line. An honest one that joins both holds the write key such a rival gave again, so it has to put that out: else the old key's texts count from then on. So it is with any end of which it does not know who made it: what is honest there comes back by a word, and no end is left over.

## The hostile side
- **Who holds replaced keys** makes rivals alone, wherever it puts out, joins or hands over what.
- **Who is in and admin** may put out an honest line. It may as well replace the keys by a date, or purge.
- **A writer behind F, or an admin of T,** may answer with a word that names little: what only had come in time, from people gone, is hidden.
- **Who was once admin and has a friend** can make up a lowering of whoever answered, by that friend, so whoever comes new is asked.
- **Who left as admin with an empty list** takes along whom it let in: it could have revoked them. A second leave of another list, dated back, is a fork for who comes new.
- **Who left as less than an admin** cannot be told from two who race for a link of one use, so its leaves never strike each other, and what it signs from before its leave stands until an admin's node closes it (spec/permissions.md §2.5): better one too many let in, which is seen and ended, than honest people thrown out.
- **Two honest leaves of one admin made apart, with lists that differ**, are such a fork too, until an admin of T revokes that actor anew. A node vouches for one leave against the other only for what it had by the limit of spec/validity.md §1.8 (In time): else who left has an admin who was away vouch for a leave dated back.
- **Replaced write keys**, where an admin succession comes whose author had not heard of the write succession: what they signed after that one, and somebody had before the admin succession, counts. Asking about every write succession held would let whoever has an old write key hide honest text by one dated back.

## Modelled
core/test/roles-model. Each rule has a story that fails without it (`Off` in `model.rs`; `tests/attack.rs`).
- **Which sets a node goes by** (`names.rs`): people replace and join apart, one joins all, then somebody with replaced keys makes things up, hands over, gives keys again.
- **One thing** (`dated.rs`): whoever is revoked, has left or holds a link's text makes up anything.
- **People behind actors** (`settle.rs`): four at most, two actors, one behind the other; revokes, grants, leaves and texts made apart, then all hear all, and one comes new. By these rules none of 4,500 runs goes wrong, but 2 that never rest beside a fork; of 1,200 without words some 70, without answers 11.
- **Shown by no run**: that an answer which names nothing is needed, as every thing here has something of its actor's to speak for. Where a thing holds nothing of F's but one act that one node had in time, nobody else would ever answer.

**Not modelled**: blind stores, grants signed at the level that deputizing asks, snapshots, limits, causes and `told`.

## Turned down
- **Answered as read twice**, with what came in time and without. It asks two more readings of every node. A taking says the same in one.
- **A set stays current unless replaced by all it came of**, by equal keys, or passed set by set: 373 of 60,000 runs left the honest last set beside another, or moved a node.
- **One handed over passed over where some way leads back**: who holds an old key of the set it goes to undoes it.
