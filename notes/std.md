# Standard data: notes, contacts, events
> Summary: The first-party schemas (`schema/*.osis`): why notes, contacts and events are shaped so, the four kinds of time, what was left out of vCard and iCalendar, what is open.

First-party data that is not core lives in `schema/`, one file per schema. Apps generate typed keys from those files in a build script. Tests are modules of core/osis's `it` binary.

## Time
Be careful with dates: a timestamp is right for many things and wrong for the rest. There are four kinds (spec/data-model.md §3):
- **Instants** (`timestamp`): when something happened.
- **Civil days** (`date`): a birthday, an all-day event. Never a timestamp: the day starts at a different instant in every zone.
- **Wall-clock times** (`localtime` with a zone name): how people mean calendar events. They resolve to an instant when read, so a weekly 9:00 stays 9:00 across clock changes. In a gap, resolve forward by the gap; in an overlap, take the earlier instant. With no zone, the time floats.
- **Durations**: exact milliseconds. "Every month" is recurrence, not a duration.

Dates and local times are single values, not structs. A struct merges field by field, so two people moving one meeting could get a day from one and an hour from the other.

## Notes
A note is `name.0` and `body.0`, both core. `body.0` is the one freeform markdown aspect, used for an event's or contact's notes too.

## Contacts
- Many small aspects, so a thing with only emails is a contact. Entries are keyed maps, so concurrent additions merge.
- A **profile** is the same aspects on the thing an account shares with its contacts (notes/accounts.md). What a user writes about a contact overrides it field by field.
- Left out of vCard: photo (until there is a file type), gender, language, geo, keys, categories, and import bookkeeping.

## Events
- Start and end are separate aspects, so they merge apart; an end before the start is the app's to flag. An end given as a duration moves with the start. An end day is inclusive: iCalendar's exclusive one is the commonest import bug.
- An occurrence is named by its nominal start, so a zone rule change never orphans an exception. A changed occurrence is its own event.
- Sharing an event is an ordinary grant: no attendees or RSVP.
- Left out of iCalendar: the rarer recurrence rules, attachments, priority, todos, journals.

## Open
- Recurrence and zone resolution as a shared library: the app's `time` does it.
- Import and export for vCard and iCalendar.
- Files (a blob with a mime type).
- Scenarios over several nodes (a notebook shared through a tag, a profile overridden, a shared calendar).
