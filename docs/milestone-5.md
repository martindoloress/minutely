# Milestone 5: Calendar

Plan for the calendar step listed under "Later" in [scope.md](scope.md). It builds on the tray app from [milestone 3](milestone-3.md) and the beta from [milestone 4](milestone-4.md).

**Goal:** a meeting recorded during a calendar event takes the event's title and knows who was invited. Claude uses those names in the notes where it can tell who said what. Then Minutely offers to record whenever you join a Teams call.

**Done when:** for a week of your own meetings:
- every meeting that had a calendar event gets that event's title, with no renaming;
- 1:1 notes name the other person throughout;
- group-call notes name people only where the transcript makes it clear, and never put a name on the wrong person;
- joining any Teams call while nothing is recording brings up a prompt to record it, named after the calendar meeting when there is one, and nothing else does;
- with "Start automatically" on, joining a Teams meeting on the calendar starts recording, and an unscheduled call still only prompts.

## Who said what: what's possible

The Others track is one stream: Teams mixes everyone else into the audio it plays. Nothing in the recording says who is talking, so names have to come from somewhere else. There are three ways, from cheap to costly:

1. **The invite, for 1:1s (this milestone).** If the event has exactly one other person, Others is that person. That's certain, apart from someone unexpected joining, and 1:1s are a big share of meetings.
2. **The invite plus clues in the transcript, for group calls (this milestone).** Claude gets the attendee list and uses a name only when the transcript settles it:
   - someone introduces themselves, or is greeted ("Morning, Priya"), and replies;
   - someone is asked something by name and the next Others line answers it;
   - a task is handed out by name ("Sam, can you send that over?" / "Yep, will do").

   This is the same rule the notes already follow, but now names are spelled right and Claude knows who could have been there. The rest stays "Others". Wrong names do more harm than missing ones, since the notes get shared with the same people.
3. **Telling the voices apart (later, its own milestone).** Speaker diarization on `others.wav` splits it into Speaker 1, 2, 3. That gives turns but not names. The names would come from clues as in way 2, or from you labelling a speaker once in the app, with Minutely keeping a voiceprint per person to recognise them next time.
   - whisper.cpp's own tinydiarize only works with a small English model, not large-v3-turbo, so it's out.
   - [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) can run a pyannote segmentation model plus a speaker-embedding model locally, from C, in about 30 MB. It was the likeliest route; [milestone 6](milestone-6.md) chose FluidAudio instead.
   - Voiceprints count as biometric data. They'd stay on the laptop, be opt-in, and be deletable per person.

Teams knows who is talking, but the only ways to get that are its own transcription (visible to everyone, which is what "bot-free" avoids) or reading its window, which breaks with every Teams update. Neither was planned here; [milestone 6](milestone-6.md) reads the window after all, as one source of names with fallbacks.

## Key decisions (2026-12-15)

- **The calendar is read through Claude's Microsoft 365 connector.**
  - Minutely runs `claude -p` with only the connector's `outlook_calendar_search` tool allowed, and Claude replies with the events as JSON. It's the same Claude Code, on the same company account, that already writes the notes, so the "Claude only through Claude Code" rule holds.
  - Why not Microsoft Graph directly: Minutely would need its own app registered in Interfi's Entra ID, and staff can't open the Entra admin center. Registering it in a directory of our own would make it an unverified outside app. The connector is an app the company has already let in, so there's nothing to register and nothing for IT.
  - Why not macOS Calendar (EventKit): it only works if the Exchange account is added in Internet Accounts, and it adds a calendar permission prompt. It's kept under "Later" as a fallback.
  - Tested 2026-12-15 on this Mac: `claude -p` with Haiku found the day's 6 events in 11 seconds, for under 1 cent, with no permission prompt.
- **What the connector gives, and what that limits.**
  - Per event: `subject`, `start`, `end`, `organizer`/`organizerName`, `attendees`/`namedAttendees` (each with `name` and `address`), `isAllDay`, `isCancelled`, `showAs`, `calendarOwnerResponse` (your own response only), `location`, `summary`, `recurrence` and a few more.
  - There's no response per attendee, so people who declined can't be dropped. The prompt already says the invite list isn't who joined.
  - There's no Teams flag. "Is this a Teams meeting" is worked out from `location` and `summary`, which Teams invites fill with "Microsoft Teams Meeting" (to confirm in step 0).
- **Claude fetches; code decides.**
  - Claude is asked for the events between two times, as a JSON array with fixed fields and nothing else. It doesn't pick the meeting.
  - The CLI checks the JSON: every field typed as expected, times parseable and inside the window asked for. Anything else counts as "no calendar" for that recording, never as a guess.
  - Picking is plain code, so it can be tested: events that aren't cancelled, aren't all-day, you haven't declined, and are on now or start within the next 10 minutes. Teams meetings come first, then the one whose start is closest. If two are still level, the scratchpad asks.
- **Less is kept than is fetched.**
  - The connector fetches each event's `summary` (part of its description), and it passes through Anthropic like transcripts already do. Claude is told to use it only for the Teams check and never to return it.
  - Kept in the session's `event.json`: title, start, end, organizer, attendee names and addresses, whether it's a Teams meeting, and how it was picked.
  - Sent to Claude for the notes: the title and attendee names. No addresses.
  - Meeting rooms are dropped from the attendee list where the connector shows them as such (to confirm in step 0).
- **The lookup runs in the background.** It takes about 10 seconds and needs the network, so recording starts at once and never waits for it. The scratchpad shows the title when it arrives. With no answer in 60 seconds, or no network, the meeting just has no event, and the title comes from Claude as now.
- **The calendar title becomes the meeting's title.**
  - It's set in code when the notes are saved, not left to Claude, so a recurring meeting always has the same name. The date in the file name tells the occurrences apart.
  - It always wins over Claude's title, even when it's generic ("Catch up", "Sync") (decided 2026-12-15).
  - Renaming in the app still works and wins.
- **No connector is fine.** The calendar is optional: Setup lists it, but it's not a failing check. Without the connector, or with "Use my calendar" off in Settings, everything works as today.
- **Joining a Teams call brings a prompt to record. Starting on its own is an opt-in setting.**
  - The sign you've joined is Teams starting to use the mic, which macOS reports without anything being recorded. The calendar only decides what the prompt says.
  - A Teams meeting on the calendar gets "‹title› has started. Record it?". A call that isn't on the calendar (ad hoc, or someone rings you) gets "You're on a Teams call. Record it?" (decided 2026-12-15).
  - A meeting missing from the day's list, because it was added in the last hour, triggers a fresh lookup before the prompt, so it still gets its title, about 10 seconds later (decided 2026-12-15).
  - A notification with **Record** is enough; no window opens (decided 2026-12-15).
  - **Start automatically** is an opt-in setting, off by default (decided 2026-12-15).
    - With it on, a Teams meeting on the calendar starts recording when you join, instead of asking. A notification says "Recording ‹title›. Let everyone know." with **Stop**.
    - Unscheduled calls still only prompt, so a quick call someone rings you with isn't recorded without you choosing to.
    - It's off by default because it records people before you've told them, and the notification is there to remind you to.

## Steps, each with a checkpoint

0. **Check what the connector returns.**
   - For a day with a Teams meeting, a non-Teams meeting, an all-day event, a meeting room booking and a declined meeting, see what `outlook_calendar_search` returns. Check the time zone of `start` and `end`, what `location` and `summary` hold for a Teams invite, how rooms appear and what `calendarOwnerResponse` says for declined. Look at it yourself; nothing from it goes in the repo.
   - Check both testers have the Microsoft 365 connector connected in claude.ai, and that `claude mcp list` shows it as Connected for them.
   - Checkpoint: the fields this plan relies on are there, and the Teams check and room filter rules are written down.
   - Found 2026-12-15, from a week of this Mac's calendar:
     - **Times.** Asked with a date range and `order`, `start` and `end` are a wall-clock `dateTime` ("2026-12-15T09:30:00.0000000") with the mailbox's **Windows** time zone name ("AUS Eastern Standard Time"), not UTC. Foundation doesn't know Windows names; ICU's `ucal_getTimeZoneIDForWindowsID` in libicucore does ("Australia/Sydney"). The free-text search path (`query` without dates or `order`) returns UTC with a trailing Z and most fields null instead, so the prompt always asks for a range. A range given as ISO 8601 with an offset is read correctly.
     - **Teams check.** Every Teams invite seen has `location` "Microsoft Teams Meeting". `summary` is cut at about 250 characters, so its teams.microsoft.com link can be cut off. Rule: Teams when `location` contains "Microsoft Teams" or the summary has a teams.microsoft.com link. Leave and away all-day events carry a Teams location too; they're skipped as all-day anyway.
     - **You in the attendees.** You're listed when invited, but not when you organized it, and the organizer isn't always in the attendees. So the people in a meeting are the organizer plus the attendees, deduplicated by address, minus your own address, which comes from the connector's `get_me` in the same call.
     - **Cancelled** events stay on the calendar with `isCancelled` true and "Canceled: " in the subject.
     - **Declined:** none seen. Outlook removes declined meetings by default; `calendarOwnerResponse` "declined" is still skipped. Seen values: `accepted`, `notResponded`, `organizer`. `showAs` "tentative" is kept as a normal meeting.
     - **Rooms:** no room resources appear in this calendar (a room named in an event's subject was an ordinary event), and the connector gives no attendee type. No room filter for now; revisit if one turns up as an attendee.
     - `attendees`/`namedAttendees` are null, not empty, with no invitees. A day of 6 events took 18–21 seconds and about 1 cent with Haiku.
     - **Flags.** `--tools ""` hides the connector's tools as well (they're deferred behind ToolSearch), so it can't be used. `--setting-sources ""` keeps the claude.ai connectors. Claude Code needs `USER` to find its login in the keychain, so `Notes.run` fills in `HOME`, `USER` and `LOGNAME` when the environment lacks them.
     - Still to do: check both testers have the connector connected.
1. **`notes calendar`.**
   - `notes calendar [--from <time>] [--to <time>] [--json]` runs `claude -p` with:
     - `--allowedTools=mcp__claude_ai_Microsoft_365__outlook_calendar_search` (with `=`: the flag takes several values and would swallow the prompt otherwise);
     - `--model haiku`, `--output-format json`, stdin closed, and a neutral working folder;
     - the same Claude Code lookup (`MINUTELY_CLAUDE`, the fallback locations) and timeout handling as `summarise`.
   - It prints the events and marks the one it would pick for "now". This is the way to check picking without recording.
   - Tests, with canned connector replies: overlapping events, all-day, cancelled, declined, Teams and not, a tie, bad JSON, times outside the window, a reply with extra text around the JSON.
   - `notes check` gets an optional check: is the Microsoft 365 connector connected (from `claude mcp list`, run only when the checks run).
   - Checkpoint: `notes calendar` lists today's meetings correctly, and the built app's `notes` does the same with an empty environment.
   - Built 2026-12-15 (`capture/Sources/notes/CalendarLookup.swift`): `notes calendar [--from] [--to] [--at] [--json]`, where `--at` picks for another moment, so picking can be checked without a meeting on. Claude is asked for whole local days and copies fixed fields; the code reads the times, rejects the whole reply if one event is malformed or outside the days asked for, and picks. `MINUTELY_CALENDAR_TIMEOUT` (default 60 seconds). Tests in `capture/Tests/notesTests` (`cd capture && swift test`), all with made-up names. `notes check` has an optional "Calendar" check from `claude mcp get "claude.ai Microsoft 365"` (about 2 seconds, no tokens); not connected shows as "–", never as a problem.
   - Fixed 2026-12-17: an event without a title comes back with a null subject, and that rejected the whole day. It's now called "(no title)", as in Outlook, and never titles the notes; a guest's missing name or address is fine too. Times and flags are still strict.
  - Checked: today's 6 events listed with the right times, Teams marks, cancelled and all-day skips and people counts, and the right pick at 09:31 and 11:05, from a terminal, with `env -i`, and from the built app's own `notes` with `env -i` (that run took 30 seconds, half the timeout: watch it).
2. **The event goes with the recording.**
   - When `notes record` starts, it starts the lookup in the background. When it ends, the recorder writes `event.json` and sends an `event` line in `--events` with the title and the other choices.
   - The scratchpad shows the title and **Change** (other events around now, or "Not a calendar meeting"). A change rewrites `event.json` through a temporary file and rename, like `bullets.md`.
   - If the lookup is still running when the recording stops, `event.json` is written when it ends, and the notes job waits for it, up to the same 60 seconds.
   - Settings: "Use my calendar", on by default when the connector check passes.
   - Checkpoint: start a recording during a calendar meeting and see its title in the scratchpad within about 15 seconds. Change it, and `event.json` follows. Start one with the network off, and the recording is unaffected.
   - Built 2026-12-15:
     - The recorder starts `notes calendar --session <dir> --at <start>` as its own process, so stopping never waits for Claude and doesn't cut the lookup short. It holds its pid in `.event-lookup` while it runs, writes `event.json` when it ends (with an `error` when there's no calendar), then the recorder passes the file on as a `calendar` line (named so to keep it apart from the `event` key every line has). `started` says whether a lookup began. The log says only whether an event was found, never its title.
     - `event.json`: `{"version": 1, "at", "event": {…} or null, "picked_by": "calendar" | "you" | null, "ambiguous", "choices": [{…}], "error"?}`, each event as `notes calendar --json` gives it (title, start, end, organizer, attendees with addresses, teams, …). The choices are the pick's candidates, then other events on within an hour of the start, never cancelled, declined or all-day ones.
     - `summarise` waits while `.event-lookup` is there and its process is alive, up to the lookup's timeout plus 15 seconds from when it started.
     - Scratchpad: "Finding the meeting in your calendar…", then the title with **Change**, "Which meeting is this?" with the choices when two are level, "Not a calendar meeting", or "No calendar for this recording" (the reason on hover). Change rewrites `event.json` (`picked_by` "you") through `.event.json.tmp` and a rename; only while still recording.
     - Settings: **Calendar: Use my calendar** (`useCalendar` in settings.json). Unset means on when the setup check finds Microsoft 365 connected; the lookup checks that itself first (about 2 seconds, no tokens), so nobody without the connector pays for a lookup.
   - Checked so far: the recorder in the app's mode (`record --events --all`) sends `started` with `calendar: true` and then `calendar`, and stopping 3 seconds in left the lookup running; `summarise` waited for it and `event.json` arrived 20 seconds later. The lookups took 20–34 seconds, slower than step 0's 11. Still to check in the app: the title in the scratchpad during a real meeting, Change, and the network off.
3. **Notes use the event.**
   - The prompt gets a `<meeting>` block before the transcript: the title, and the attendees by name, marked as the invite list ("not everyone may have joined, and others may have joined").
   - 1:1 rule: when the invite has exactly one other person, the rules say "Others" is that person unless the transcript clearly shows someone else.
   - Group rule: names may only be people in the invite list or said in the transcript. Each name needs a clue of the kind listed above. Owners in action items follow the same rule.
   - Above about 25 invitees, only the title and organizer are sent.
   - `save` sets the `# ` heading to the event title.
   - New synthetic eval transcripts: a 1:1 with an invite; a group call with self-introductions; a group call with no clues, where no names should appear; an invite where someone who's in the list never speaks. Add the checks to `eval/checklist.md`.
   - Checkpoint: `eval/run.sh` passes the new cases. No eval run puts a name on a line that isn't that person's.
   - Built 2026-12-15:
     - `Notes.meeting(session:)` reads event.json's picked event: the title, the organizer's name and the invitees' names (never addresses; an invitee with no name is counted, and stops a 1:1 being assumed). The prompt gets it as a `<meeting>` block after my bullets and before the transcript; above 25 invitees, only the title, organizer and a count.
     - The rules about names (`Notes.nameRules`) depend on the meeting: without one they're as before. With one: the invite list isn't who joined; a 1:1 makes Others the one invitee unless the transcript shows someone else; a group call names someone only on an introduction, a greeting or question by name answered by the next Others line, or a task handed out by name and accepted, for that exchange only, and never because a line fits someone's job; a misheard name that sounds like an invitee is that invitee, spelled as the invite has it. The templates' owner line now defers to those rules.
     - `summarise` and `save` set the notes' `# ` heading to the event title (`Notes.titled`), so the file name follows it.
     - Evals 05–08 (`eval/transcripts/*.event.json`, made-up people) and their checks in `eval/checklist.md`. `eval/run.sh [model] [template] [name...]` now runs just the named ones.
   - Checked: 32 unit tests pass. Sonnet, default template, across 1–7 runs each: 05 names Priya throughout, spelled from the invite, and 07 names nobody. 06 names Carlos and Mei only where they were asked by name, and never Hannah. 08 never names Ravi or Noor and gives Siobhan the write-up in 4 runs of 6 (the others leave it as Others, a miss rather than a wrong name). Before the last two rule changes, one run put "Siobhan's team" on a reply to a question asked of the whole call; none did after them. One soft miss remains: 06 sometimes credits a "from the data side" line to Mei from her role (1 run in 3). 01–04 come out as before, with titles following the events.
4. **The app shows the event.**
   - The notes list shows the event title while transcription and notes are still running, not the date and time.
   - The viewer shows the attendees under the title.
   - The search index includes the event title and attendee names, so searching a person's name finds the meetings they were invited to.
   - `minutely-mcp`: `get_meeting` returns the event, and `list_meetings` takes an optional `attendee` filter ("my meetings with Priya this month").
   - **Sync with calendar** on a meeting in the viewer, for one that has no event (the lookup failed, the calendar was off, or it was recorded before this milestone) or picked the wrong one:
     - it runs `notes calendar` for the recording's start and end, and lists the events then with the same picking rules, the likeliest first, plus "Not a calendar meeting";
     - picking one writes `event.json`, sets the title unless the meeting was renamed in the app, and updates the search index;
     - then it offers **Regenerate notes**, since names only appear once the attendees are in the prompt. That reuses the transcript: one notes call, no transcription.
   - Checkpoint: searching a colleague's name in the app, and asking Claude Desktop about "my last meeting with X", both find the right meetings. Sync with calendar on a meeting recorded before this milestone gives it the event's title, and regenerating names the other person in a 1:1.
   - Built (2026-12-16):
     - `crates/store/src/event.rs` reads `event.json`'s picked event, by name only (addresses are never read), and writes it atomically for both Change and Sync. A meeting with no notes yet takes the event's title, and each meeting carries its people (the organizer, then the others invited).
     - Index schema 2: a `people` column (weight 8, between the title and the notes) and the event's title added to the title column when the notes have another; `event.json` is part of each session's signature, so a lookup, Change or Sync re-indexes it. A name match shows "Invited: …" in the results. The index is rebuilt once on upgrade.
     - `minutely-mcp`: each line in `list_meetings` and `search_meetings` ends "with A, B, C +N"; `get_meeting` adds "From the Teams meeting", "Organizer:" and "Also invited:" (up to 40 names); `list_meetings` takes `attendee`, part of a name, ignoring case and accents, matched against the calendar's names only.
     - Renaming in the app also writes the session's `title.txt`. The CLI uses it ahead of the event's title when writing notes (`Notes.heading`), and Sync leaves the title alone when it's there. Before this, Regenerate replaced a rename with the event's title.
     - Sync with calendar (`app/src-tauri/src/sync.rs`) runs `notes calendar --json --from <start> --to <stop> --at <start>`, which now also returns `ranked`: the pick's candidates, then every other event in the range by closeness, never cancelled, declined or all-day ones. The events found stay in the app, so the page only sends back which one. Picking one writes `event.json` (`picked_by: "you"`), sets the title unless renamed, re-indexes, and asks "Write the notes again?" with the meeting's template.
     - Checked: past dates work through the connector (a day two weeks back, 16 s, under a cent). On a real recording from the day before, the lookup ranked the one live Teams meeting first and left out two cancelled ones (18 s). Tests: store 23, MCP 11 (+1 over stdio), Swift 34.
     - Still to do: the in-app checkpoint above, on real meetings.
5. **The prompt to record when you join a Teams call.**
   - The app keeps the day's events: one `notes calendar` lookup at launch and on waking, then once an hour, so most prompts never wait on Claude.
   - A **Meetings** submenu in the tray menu, below Open scratchpad, shows exactly what Minutely holds for the day. The list is held in memory only and goes when the day or the app ends.
     - One line per event: time, title, "Teams" when it counts as a Teams meeting, and the number of people. Declined, cancelled and all-day events are greyed with the reason, so you can see why one won't prompt.
     - Each event has its own submenu with the organizer and attendee names (Tauri menu items have no tooltips).
     - At the bottom: "Synced 10:42" (or why the last lookup failed) and **Sync calendar**, which runs the lookup now, for a meeting added or moved since the last one. One click is one lookup; clicks while one is running don't start another.
     - With the calendar off or not connected, the submenu says so and links to Settings.
   - It watches whether Teams is using the mic, all day, while nothing is recording. The Core Audio process objects the recorder already uses tell this without recording anything. The prompt fires when Teams goes from not using the mic to using it.
   - Then:
     1. A Teams meeting in the day's list, from 5 minutes before its start until its end: the notification says "‹title› has started. Record it?" at once.
     2. None in the list: a fresh lookup for now. If it finds a Teams meeting, the notification names it, about 10 seconds after joining.
     3. Still none, or the lookup fails or takes over 20 seconds, or the calendar is off: "You're on a Teams call. Record it?".
   - Clicking **Record** starts recording with that event already picked (none for an unscheduled call), so recording start does no lookup of its own.
   - Asked once per call: not again until Teams has let go of the mic for 2 minutes, since Teams briefly drops and retakes it when devices change (see the mic dropout in milestone 3). At most one fresh lookup per call.
   - Settings: "Ask to record when I join a Teams call", on by default.
   - **Start automatically** (Settings, off by default, only offered when the calendar works):
     - In case 1, recording starts at once instead of the prompt, with that event picked. The notification says "Recording ‹title›. Let everyone know." with **Stop**.
     - In case 2 it waits for the fresh lookup, then starts if that finds a Teams meeting, so it loses about 10 seconds for a meeting added in the last hour.
     - Case 3, an unscheduled call, gets the usual prompt.
     - **Stop** from the notification ends the recording and keeps it like any other. A recording that's stopped within 30 seconds, and has had no bullets typed, is treated as a mistake: its folder is deleted and no notes are written.
     - It starts once per call, under the same 2-minute rule as the prompt. Stopping it yourself doesn't make it start again in the same call.
     - The recording stops as any other does: by hand, or after 10 minutes of silence once the call ends.
   - Checkpoint: over a day of calls:
     - each calendar Teams meeting you join gets its titled prompt within 30 seconds, including one created less than an hour before;
     - after adding a meeting and clicking **Sync calendar**, the Meetings submenu shows the new sync time and the meeting, marked Teams or not as it should be;
     - an unscheduled Teams call gets the untitled prompt;
     - no prompt for a meeting you skipped, a call you're already recording, or a device change mid-call;
     - with Start automatically on, each calendar Teams meeting starts recording when you join, an unscheduled call still prompts, and Stop within 30 seconds leaves nothing behind;
     - the lookups cost under 10 cents a day.
   - Built (2026-12-16):
     - Checked first with `notes watch` during a Meet now: Teams takes the mic on the pre-join screen (through `com.microsoft.teams2.modulehost`), not while idle. Joining drops it for about 16 seconds and a new modulehost process takes it. Mute doesn't change it, and leaving lets go.
     - `notes watch --json`: a line whenever Teams starts or stops using the mic, read from Core Audio's process list once a second, so nothing is recorded. It exits when stdin closes.
     - The recorder now follows Teams onto new processes: it listens for changes to Core Audio's process list and sets the tap's processes (`kAudioTapPropertyDescription`). Before this, a recording started before joining, by the prompt or with the hotkey on the pre-join screen, tapped only the old processes and probably got no call audio. Still to confirm on a real call.
     - `notes record --events --event-json <doc>`: the app gives the recording its event.json, so there's no lookup.
     - `notes calendar` accepts events that touch the edges of the range: the connector returns yesterday's all-day events, which end at midnight, and these used to reject the whole reply. They're dropped from the list.
     - `app/src-tauri/src/calls.rs`:
       - Holds the day's events: a lookup once the setup checks are in, hourly, on waking (a minute that took over 150 seconds), and 10 minutes after a failure.
       - The Meetings submenu.
       - The watcher.
       - The 2-minute rule.
       - The three cases. The fresh lookup waits up to 30 seconds, not 20, since lookups take 17–20 seconds here.
       - The event.json given to the recorder: the pick first, then the other events within an hour.
       - Its picking and time parsing are plain functions with tests.
     - Notifications have buttons (categories in `notify.rs`): Record on the prompt (clicking it records too) and Stop on "Recording ‹title›". In `tauri dev`, where there are no notifications, the prompt is a dialog.
     - Settings: "Ask to record when I join a Teams call" (`askToRecord`, on) and "Start automatically" (`startAutomatically`, off, shown when the calendar is on). An automatic recording stopped within 30 seconds with no bullets is deleted.
     - Checked in the dev app: at launch during a Teams meeting, the fresh lookup found it (17 s), the prompt was titled with it, and Record started a recording with "event given by the app".
     - Still to check in the built app: the notification buttons, Start automatically, and the checkpoint above over a day of calls.
6. **A week of use (the done check).** Use it for every meeting, and keep the friction log. Check every named line in the notes against what you remember.

## Risks to watch

- **Wrong names in shared notes.** That's the most damaging failure here. The eval cases in step 3 must include calls where the right answer is no names at all, and they must keep passing whenever the rules or template change.
- **The connector changes.** Its tool name, fields or behaviour can change without notice, and Minutely depends on them. The JSON check makes a change show up as "no calendar", not as wrong data. The canned replies in step 1's tests record what it returned when this was built.
- **Claude gets the JSON wrong.** It could drop an event, mangle a time or wrap the JSON in text. The code checks every reply and never fills gaps. If it happens often, ask Claude to return the tool's raw reply instead and parse that.
- **Invite lists differ from who's on the call.** People forward invites, join without one, or skip, and declines aren't visible. The prompt says so; the 1:1 rule keeps an "unless the transcript shows otherwise" clause.
- **Testers without the connector.** Each needs it connected in their own claude.ai account. Their beta guide needs a line on it.
- **Cost and limits.** Each lookup is a small Claude call on the company account: about one per recording, about ten a day for step 5's list plus any **Sync calendar** or **Sync with calendar** clicks, and one per call that isn't in the list.
- **Recording without telling people.** With Start automatically on, recording begins before you've said anything. The notification reminds you, the setting is off by default, and the beta guide needs a line on telling people.
- **Prompts for calls you don't want recorded.** Every Teams call brings a prompt, even a two-minute one. If that gets annoying, the setting turns it off; a later option could ask only for calendar meetings.

## Out of scope for this milestone

- Telling the voices apart (diarization) and voiceprints. That's way 3 above, its own milestone.
- Starting on its own for unscheduled calls.
- Writing anything back to the calendar (for example, adding the notes to the event).
- Microsoft Graph with an app registration of Minutely's own.
- Keeping the event's description, or reading Teams chat.

## Later

- macOS Calendar (EventKit) as a fallback for anyone without the connector.
- Graph directly, if IT ever registers Minutely in Entra ID: faster, free, with attendee responses and a real Teams flag.
- Diarization with sherpa-onnx, then naming speakers from clues or a one-time label in the app, then opt-in voiceprints.
- ~~Stopping on its own when Teams lets go of the mic~~: built in 1.1.0 (see milestone 6, 2026-12-17).
- Notes templates picked per recurring meeting (for example, standups get a shorter one).

## Open questions

- [x] Where does the calendar come from? Claude's Microsoft 365 connector. Staff can't register apps in Entra ID, so Graph directly is out for now (decided 2026-12-15).
- [x] Should the calendar title always win over Claude's title, or only when it isn't generic? Always, generic ones included (decided 2026-12-15).
- [x] Auto-start: "ask, don't start", and is a notification enough? Yes: a notification with Record, no window (decided 2026-12-15).

## Progress

- Planned 2026-12-15.
- 2026-12-15: step 0 checked on this Mac (the testers' connectors still to check). Step 1 built: `notes calendar`, its tests and the optional calendar check.
- 2026-12-15: step 2 built: the lookup as each recording starts, `event.json`, the meeting and Change in the scratchpad, and "Use my calendar". Its app checkpoint is still to do, during a real meeting.
- 2026-12-15: step 3 built: the event in the notes prompt, the 1:1 and group-call name rules, the event title as the heading, and evals 05–08.
- 2026-12-16: step 4 built: the event in the list, viewer, search and `minutely-mcp`, renames kept in `title.txt`, and Sync with calendar. Its in-app checkpoint is still to do.
- 2026-12-16: step 5 built:
  - `notes watch`;
  - the recorder following Teams onto new processes;
  - the day's events and the Meetings submenu;
  - the prompt to record, with a Record button;
  - Start automatically.
  
  The prompt worked in the dev app. The built app's notifications, and a day of calls (the checkpoint), are still to do.
- 2026-12-16: the beta guide covers the connector, the prompt, the Meetings menu and Start automatically. **Milestone 5 is marked complete**, built but not yet tested in use: still open are step 5's checkpoint (a day of calls in the built app, and the recorder following Teams when you join after starting on the pre-join screen), the in-app checkpoints of steps 2 and 4, the testers' connectors, and step 6's week of use. They're carried into the testing that follows, with a release (a new version through `scripts/set-version.sh` and `scripts/release.sh`) to hand the calendar to the testers.
- 2026-12-21: a call that isn't the meeting. A one-to-one Teams call made during a day-long event (00:00–23:59, with a Teams link, not marked all day) was given that event's title and invite list, since the meeting was picked by its time alone. Now: an event of 12 hours or more is never picked by itself, only offered (`CalendarLookup.longest`, `LONGEST` in `calls.rs`); with Accessibility, a call that had no Join screen within 10 seconds isn't the meeting on now (`through_join_screen`), and starting by hand during a call uses what the call was worked out to be (`preset_for_call`); and before the voices are named and the notes written, a pick the calendar made is taken off when Teams showed people on the call and none of them were invited, the organizer included (`CalendarLookup.checkPick`, `picked_by: "check"`). Known limit: an invite sent to a group, whose members aren't listed, can look like nobody invited joined. Still to try on a real meeting and a direct call.
