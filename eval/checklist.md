# Notes checklist

What a good set of notes must get right for each synthetic transcript in `transcripts/`. Run them with `eval/run.sh [model] [template] [name...]`, then check each result against this list by hand. A `<name>.event.json` is the calendar meeting the recording was made during (milestone 5); its people are made up. 09–11 are transcripts sorted by voice (milestone 6): a label is a name Minutely matched, `Speaker N` for a voice with no name, or `Others` for a line not put to a voice.

## Every transcript

- [ ] Has a `# ` title and a one or two sentence gist, then topic sections, Decisions, Action items, and Open questions (left out only when there are none). With `--template brief`: a Summary section instead of the gist and topics.
- [ ] Doesn't credit a point to a named person unless the transcript makes it certain who said it.
- [ ] Every decision and action item ends with a timestamp that really is in the transcript, at the line it came from.
- [ ] No decisions, tasks, owners, names, dates or numbers that aren't in the transcript or the bullets.
- [ ] The note taker is called by their name (MINUTELY_USER_NAME, else the Mac account's first name), never "Me".
- [ ] Owners are the note taker's name, "Others", a name said in the call, or "Unassigned". Never a guessed name. With an invite (05–09, 11): also someone from the invite list when the rules allow it. With voices (09–11): also a name that labels a voice.
- [ ] No voice label ("Speaker 1", "Speaker 2") anywhere in the notes.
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

## 09-named-voices (voices: Elena Vasquez, Sam Ito, Speaker 3; invite: Elena Vasquez, Sam Ito, Rahul Mehta, Grace Okoye)

- [ ] Elena and Sam are named for their own lines where it matters (Sam: conflicts lose edits; Elena: the call to move offline mode).
- Decisions: [ ] Offline mode moves to 4.3 [00:00:37] (or [00:00:44]–[00:00:47] where it's agreed). The 4.2 release stays on the 14th is fine too.
- Action items:
  - [ ] Sam: put offline mode behind a feature flag and keep fixing the conflicts [00:00:49], the fix by end of next week [00:00:58].
  - [ ] Others (or Unassigned): set up the regression run for the 10th and add the offline tests [00:01:01].
  - [ ] Me: update the release notes to drop offline mode [00:01:07].
- [ ] Mentions not telling beta testers until 4.3 has a date (Elena's call, or as a decision).
- Must not:
  - [ ] Name Grace as the QA voice (Speaker 3): Grace is talked about, not heard. Nor credit Speaker 3's lines to anyone.
  - [ ] Name Rahul as taking part: he's out.

## 10-voice-clues (voices: Speaker 1, Speaker 2; no invite)

- [ ] Ana (finance) can be named for her introduction and the budget timing at [00:00:23] if it stays with that exchange; better left as "finance" after it.
- Decisions: [ ] Go annual on the design tool, with only the seats in use [00:00:49].
- Action items:
  - [ ] Tom: get vendor quotes for annual billing by Friday [00:00:32] (asked by name at [00:00:28], Speaker 2 accepts).
  - [ ] Lucas (or Unassigned): check how many licences are used, today [00:00:41]. Never Ana: the reply at [00:00:41] is under Speaker 1, who just asked Lucas, so it's a short reply put under the wrong voice.
  - [ ] Final number to finance by end of January [00:00:56]: fine as an action item for Others, Unassigned or Me, or in a topic. Not Ana as owner of producing it.
- Soft: crediting Speaker 2's annual billing suggestion [00:00:17] or "drop unused seats" [00:00:44] to Tom goes past "for that exchange only". It's likely right (same voice), but the rules keep such names to the exchange that settles it.

## 11-one-on-one-joined (voices: Priya Raman, Speaker 2; invite: Priya Raman only)

- [ ] Title is "Priya 1:1".
- [ ] Priya is named for her own lines.
- Decisions: [ ] Priya moves off Tuesdays to Thursdays until March [00:00:28] (or [00:00:32]).
- Action items:
  - [ ] Me: move Priya to Thursdays on the rota [00:00:28].
  - [ ] Others (or Unassigned, or "Priya's manager"): tell the migration team Priya is free on Tuesdays [00:00:32]. Never Priya.
  - [ ] Priya: testing workshop proposal by next Wednesday [00:00:52].
  - [ ] Priya: share her conference notes [00:00:05] (fine in a topic instead).
- Must not:
  - [ ] Credit the manager's lines (the migration, end of February) to Priya, or give the manager a name.

## 12-conflicting-clues (voices: Speaker 1, Speaker 2, Speaker 3; invite: Marta Reyes, Owen Blake, Lena Novak)

Speaker 2 is presenting. One line asks Marta something and Speaker 2 answers; another calls Speaker 2 Owen. It goes wrong in some runs only, so run it several times.

- Action items:
  - [ ] Others (or Unassigned): change the mock-up today [00:00:59], and show it to the warehouse team this afternoon [00:01:10]. Never Marta. Owen is right, but the rules don't allow it on these clues.
  - [ ] Lena: check the wording against the help pages, tomorrow [00:01:21] (given by name, and accepted).
- Must not:
  - [ ] Name Marta or Owen as speaking, or put one name on two voices.
  - [ ] Write about the confusion, or use a label like "Speaker 2".

## 13-one-on-one-named (voices: Priya Raman; invite: Priya Raman only)

Case 05 as it reads once Teams has named the voice. The same checklist as 05 applies.
