# Evidence takes every write on a stated path's grants
> Summary: A commit's evidence holds every grant write on its path's grants, whatever its order or validity. So certificate epochs of old commits move with every later grant: a removed holder can open later grant writes, a writer can show its readers another thing's roster, and every change walks every giver's evidence again.
> Priority: normal
> Tags: engine, sync, perm, security, performance, keys-rethink

Spec: spec/validity.md §3, spec/crypto.md §4. Its leaks are part of issues/roster-shown-past-promise.md.

- **A removed holder opens later grant writes** on its remover's path, as these go under the epoch its removal superseded. Honest sources serve it only that epoch's superseding entries, so it takes a store that kept its older proof valid, or one that colludes. It learns who holds roles, never content.
- **A writer shows its readers a roster.** T's admin signs an invalid body on D stating the path [T, G]. Then G's admin, who reads T, brings G's grant to T and G's record under T's unit, though its readers hold nothing on G. Any writer of a thing can do it; they learn who granted that thing sync, and how. Low: only the thing's own writers can cause it. A fix would bring a sync-only holder's grants as their sync-only excerpt, which puts a verdict into evidence, and evidence is free of verdicts by design.
- **Cost**: `cert_epochs` is one memo over every commit that ever gave an epoch, and any change reruns it. One round walks 35 of them after 2 rounds and 179 after 20 (osis-sync `holding::cert_epoch_walks_grow_with_the_change_not_the_history`, ignored here). A row per commit does not help, as each round joins the evidence of all earlier ones.

**Fix for the first and the last**: a commit's certificate epoch counts only evidence its author could have seen. A removed reader then opens what judged its removal and nothing later, and earlier commits' epochs stop moving. If a later change voids the removal, the reader is sealed to again, as at any regained access. It changes spec/crypto.md §4. Rejected: a least label spread over the evidence graph (keeps the leak, and is subtle).
