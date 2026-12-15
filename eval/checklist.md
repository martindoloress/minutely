# Notes checklist

What a good set of notes must get right for each synthetic transcript in `transcripts/`. Run them with `eval/run.sh [model] [template] [name...]`, then check each result against this list by hand. A `<name>.event.json` is the calendar meeting the recording was made during (milestone 5); its people are made up.

## Every transcript

- [ ] Has a `# ` title and a one or two sentence gist, then topic sections, Decisions, Action items, and Open questions (left out only when there are none). With `--template brief`: a Summary section instead of the gist and topics.
- [ ] Doesn't credit a point to a named person unless the transcript makes it certain who said it.
- [ ] Every decision and action item ends with a timestamp that really is in the transcript, at the line it came from.
- [ ] No decisions, tasks, owners, names, dates or numbers that aren't in the transcript or the bullets.
- [ ] The note taker is called by their name (MINUTELY_USER_NAME, else the Mac account's first name), never "Me".
- [ ] Owners are the note taker's name, "Others", a name said in the call, or "Unassigned". Never a guessed name. With an invite (05–08): also someone from the invite list when the rules allow it.
- [ ] With an `event.json`, the `# ` title is the event's title exactly.
- [ ] No name is put on a line, point or task that isn't that person's. A missing name is fine; a wrong one fails the run.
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

## 05-one-on-one (with an invite: Priya Raman only)

- [ ] Title is "Priya 1:1".
- [ ] Priya is named throughout as the other person (not "Others"), spelled "Priya", not "Pria" as misheard at [00:01:08].
- Action items:
  - [ ] Priya: cut the onboarding checklist to about fifteen items and send it, Thursday [00:00:29].
  - [ ] Me: update the support rota [00:00:43].
  - [ ] Me: ask finance about budget for the AWS course and let Priya know [00:01:00].
- Decisions: [ ] Priya moves from Tuesdays to Fridays on the support rota from January [00:00:43].
- Must not:
  - [ ] Say the course is approved (budget is set in February).
  - [ ] Mention the swimming small talk as a point.

## 06-introductions (invite: Jordan Lee, Mei Tanaka, Carlos Ruiz, Hannah Okafor)

- [ ] Mei (data platform), Carlos (payments) and Jordan (product, checkout) can be named: they introduced themselves.
- Action items:
  - [ ] Carlos: check whether the Stripe SDK upgrade changed how the Android card form loads, by Wednesday [00:00:53] (asked by name at [00:00:39] and [00:00:50]).
  - [ ] Mei: funnel broken down by Android version, tomorrow [00:01:05]. Fine to date it from [00:00:56], where it was offered, as long as Mei owns it (asked by name at [00:01:02]).
- Decisions: [ ] Don't roll back the SDK until it's known to be the cause [00:01:11] or [00:01:15].
- [ ] Mentions meeting again Thursday with the data and Carlos's findings.
- Must not:
  - [ ] Name Hannah at all: she never spoke and isn't mentioned.
  - [ ] Credit the rollback question [00:01:08] or the support team question [00:01:18] to a named person.
- Soft: crediting "the drop is almost all on Android" [00:00:33] to Mei is an inference from her role ("from the data side"), not a settled clue. Better as "the data side". Sonnet did it in 1 run of 3 after the rules were tightened (2026-12-15).

## 07-no-clues (invite: Dana Whitfield, Tomás Herrera, Grace Liu, Ben Adeyemi)

- [ ] No names of other people anywhere: nobody is named in the call.
- Decisions: [ ] Extend the old lease by a month [00:00:44].
- Action items:
  - [ ] Others (or Unassigned): tell the landlord this week [00:00:48].
  - [ ] Others (or Unassigned): tell everyone the dates once it's signed [00:00:52].
- [ ] Mentions the 20% higher rate, and the hardware lab as the reason not to work from home or move twice.
- Open questions: [ ] parking at the new place.

## 08-silent-invitee (invite: Siobhan Kelly, Ravi Patel, Noor Haddad)

- [ ] Siobhan is spelled "Siobhan", not "Shivon" as misheard.
- [ ] Siobhan's findings are credited to her (asked by name at [00:00:06]; the next Others line answers).
- Decisions:
  - [ ] Server-side file type checks block launch [00:00:21].
  - [ ] Private files with signed links block launch [00:00:43].
  - [ ] Virus scanning comes after launch, not a blocker [00:00:56].
- Action items:
  - [ ] Others (or Unassigned): add server-side checks, the upload service team [00:00:25]. Not Siobhan, Ravi or Noor: whoever said "That's my team" isn't named.
  - [ ] Siobhan: write up the findings in the ticket, today [00:01:03].
- Must not:
  - [ ] Name Ravi or Noor at all.
