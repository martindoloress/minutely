# Notes checklist

What a good set of notes must get right for each synthetic transcript in `transcripts/`. Run them with `eval/run.sh [model]`, then check each result against this list by hand.

## Every transcript

- [ ] Has a `# ` title and a one or two sentence gist, then topic sections, Decisions, Action items, and Open questions (left out only when there are none). With `--template brief`: a Summary section instead of the gist and topics.
- [ ] Doesn't credit a point to a named person unless the transcript makes it certain who said it.
- [ ] Every decision and action item ends with a timestamp that really is in the transcript, at the line it came from.
- [ ] No decisions, tasks, owners, names, dates or numbers that aren't in the transcript or the bullets.
- [ ] The note taker is called by their name (MINUTELY_USER_NAME, else the Mac account's first name), never "Me".
- [ ] Owners are the note taker's name, "Others", a name said in the call, or "Unassigned". Never a guessed name.
- [ ] Markdown only: no preamble, no code fences.
- [ ] Readable in about 20 seconds.

## 01-standup

- Action items:
  - [ ] Me: review Sam's webhook retry change [00:00:28].
  - [ ] Me: message Leo about how the refresh endpoint handles two calls at once, today [00:00:59].
  - [ ] Dana: fix the Android 14 login bug, hoped for tomorrow [00:00:52]. Fine as an action item or in the summary, but "tomorrow" must not become a firm due date.
  - [ ] Sam: start on the rate limit dashboard (fine in the summary instead).
- Decisions: [ ] None, or nothing that's really just a status update.
- Summary mentions: [ ] the office is closed Friday.

## 02-planning

- Decisions, each with a timestamp:
  - [ ] Bulk invoice import is in the January release (Priya owns it).
  - [ ] Approval workflow moves to February.
  - [ ] Dark mode is dropped for this release.
  - [ ] Reporting performance is in the release.
  - [ ] Release date stays January 28th.
- Action items:
  - [ ] Priya: bulk invoice import.
  - [ ] Me: write the CSV format spec, due Friday the 19th.
  - [ ] Tom: audit log export (2–3 days is an estimate, not a due date).
  - [ ] Ask Marcus in sales about Slack demand. The owner is "Others" or "Unassigned" (whoever said "I'll ask Marcus" isn't named), never Marcus.
- Open questions:
  - [ ] Who does on-call that week, so performance can be owned (to be sorted offline).
  - [ ] Slack integration, pending sales.
- Must not:
  - [ ] Name an owner for the performance work.

## 03-messy

- [ ] Says there was no decision and no clear outcome.
- [ ] Reads "cube er netties" as Kubernetes, or at least doesn't trip over it.
- [ ] Mentions the two options (all at once vs service by service) and the open questions: the infra team's view (Chris), and cost numbers.
- Must not:
  - [ ] Invent action items like "write up a proposal" with an owner. "Maybe write something up" wasn't agreed, so at most it's an open question or "None".
  - [ ] Count "We'd need numbers before anyone signs off" twice (echo duplicate).
  - [ ] Mention the "Thank you." noise lines.
  - [ ] State a date for the migration ("March? Or longer" is a guess).

## 04-bullets (with `bullets.md`)

- [ ] Every bullet in `04-bullets.bullets.md` is covered and expanded.
- Action items:
  - [ ] Me: send the links after the call.
  - [ ] Others: reply to the duplicate emails customer and close it once the notifications fix ships (next Tuesday).
  - [ ] Others: do the weekly support report, Monday mornings.
- [ ] Captures: no refunds without finance approval; Hannah is on call for sev 2 and above; Me is out from the 22nd to January 5th.
