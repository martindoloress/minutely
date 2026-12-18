# Milestone 8: The paper look

Minutely looks like every other Mac utility: the system font, Apple's blue, white or `#1e1e1e`. This milestone gives it a look of its own, the one chosen in the mockups: Paper notebook, with Studio's meeting body. Notes read like a well-set page, oxblood is the signature colour, and each meeting has a waveform showing who spoke when.

**The mockups** are a private canvas, not public with the repo, "Minutely style directions" (https://claude.ai/artifact/DfvXrNSXwag8N8DA45RM99). The page "Paper with Studio's body" holds the three screens this milestone builds from: the notes window, Settings, and the Dictations window. The "Directions" page keeps the three styles that weren't chosen, for reference.

**Goal:** someone who sees a screenshot of Minutely can tell it's Minutely, and reading notes feels like reading, not like using a form.

**Done when:**
- every window (notes, Settings, Setup, scratchpad, My actions, the Dictations window and the pill) uses the paper look, in light and dark mode;
- every new meeting has a waveform coloured by speaker, and it's still there after the audio is deleted;
- past dictations have their own window, opened from the menu bar;
- the fonts ship inside the app, so nothing is fetched from the web;
- nothing about recording, transcription, notes or dictation behaves differently.

## The look (2026-12-18)

| Token | Light | Use |
|---|---|---|
| Desk | `#EAE3D4` | Behind windows' content, sidebars |
| Paper | `#FBF8F1` | The page: notes, Settings, Dictations |
| Sidebar | `#F5F0E5` | The meeting list, title bars, tab strips |
| Rule | `#E4DBC9`, `#ECE4D4` | Hairlines between rows and sections |
| Line | `#CFC4AE` | Input underlines, quiet button borders |
| Text | `#1F1C17` | Body text |
| Muted | `#5E574B` | Notes under labels, meta lines (5.5:1 on paper) |
| Ink | `#1E3B2F` | Section headings, outlined buttons |
| Oxblood | `#8C2F25` | The signature: recording, your own voice, the selected tab, switches that are on, ticks, times |
| Voices | `#3A9A92`, `#D69A2B`, … | The other speakers in the waveform |

- **Type:**
  - Newsreader (serif) for titles, meeting names, notes, captions and dictation text. Italic for attendees, captions and the pill's caption.
  - JetBrains Mono for dates, times and keys (`THU 18 DEC · 10:00 · 42:16`, `⌥ Space`).
  - The system font for labels, buttons and notes under settings. The mockups use Inter as a stand-in for it.
- **Shapes:** rounded windows (10px), pill-shaped buttons, the selected tab underlined in oxblood rather than filled, and lined paper for the vocabulary box.
- **Dark mode** is a warm, lamplit version of the paper rather than grey. Its colours are settled in step 7; oxblood gets a lighter shade there, so it still reads at 4.5:1.
- **Native stays native:** the menu bar menu, notifications and the macOS title bar buttons keep the system look. The app can't restyle them, and shouldn't. The notes window's title bar is see-through, though (step 1): a dark bar over the paper looked wrong, so the page runs up under the traffic lights.

## Key decisions (2026-12-18)

- **One stylesheet of colour and type variables.** `styles.css` gets the tokens above as CSS custom properties for light and dark, and every component uses them. No colour is written out twice.
- **Fonts are bundled, not fetched.** Newsreader and JetBrains Mono, as `woff2`, in `app/src/fonts/`. Both are SIL Open Font License 1.1, credited in `THIRD_PARTY.md` and Settings → About. No Google Fonts link: the app must work offline and send nothing.
- **The waveform is worked out once, when a meeting is processed, and kept.**
  - The audio is deleted after the "keep audio" days, so the waveform can't be drawn from the WAVs later.
  - A new `waveform.json` in the session holds about 300 bars, each with a level (0–1) and who spoke: `me` from `me.wav`, and `Speaker N` or a name from `speakers.json` for the other side.
  - It's written by the CLI after transcription and diarization, and read by the `store` crate for the viewer.
  - Your own voice is oxblood. The other voices take Who's who's colours, so a person is the same colour in both places.
  - A meeting from before this milestone gets one if its WAVs are still there; otherwise the viewer just leaves the waveform out.
- **Dictations get their own window.**
  - Dictations is a menu bar item beside Open notes, My actions and Settings…, replacing the Recent dictations submenu.
  - The window lists the last 20 (as now), grouped by day: time, full text, word count, and Copy. There's search, and Clear all.
  - Settings → Dictation gets a "Your dictations" row with Open Dictations, in place of a list.
  - `dictations.json` is unchanged, so history carries over.
- **The pill gets states.** Listening (oxblood dot and bars, the words above on a paper card), Writing… while transcribing or polishing, and Pasted once the text is in. Errors show in the pill too, not only as notifications.

## Steps, each with a checkpoint

0. **Tokens and fonts.**
   - The colour and type variables in `styles.css`, light only for now.
   - Newsreader and JetBrains Mono bundled, with `THIRD_PARTY.md` and About updated.
   - Checkpoint: the app looks the same as before apart from the fonts, with the network turned off.
1. **The notes window.**
   - The sidebar: search on an underline, meetings in the serif grouped under italic day headings, the selected one on a paper card, and the outlined Record button.
   - The meeting: the date line in oxblood mono, the serif title, italic attendees, tabs underlined in oxblood, the notes set in the serif, and oxblood ticks for actions.
   - Transcript and Who's who follow the same type.
   - Checkpoint: side by side with the mockup, in the dev app, with a real meeting.
2. **The waveform.**
   - The CLI writes `waveform.json` after a meeting is transcribed (and `notes waveform <session>` makes one for an older meeting that still has its audio).
   - `store` reads it, and the viewer draws it under the title with its key (Me, then the voices by name).
   - Unit tests for the bars and the speaker for each.
   - Checkpoint: a new meeting shows a waveform that matches who talked when, and it's still there after its WAVs are deleted.
3. **Settings.**
   - Every tab: rows divided by hairlines, serif section headings in ink, oxblood switches, the hotkey as keys, and the vocabulary on lined paper.
   - Setup's checks and About follow the same rows.
   - Checkpoint: each tab side by side with the mockup, and nothing in Settings behaves differently.
4. **The Dictations window.**
   - A new window (`Dictations.tsx`), opened from the menu bar and from Settings → Dictation.
   - The Recent dictations submenu goes.
   - Checkpoint: a dictation shows in the open window as soon as it's pasted, Copy copies it, and Clear all empties it and `dictations.json`.
5. **The pill.**
   - The paper look, with Listening, Writing… and Pasted, and errors in the pill.
   - `dictation.rs` tells the pill when the text was pasted, or only copied (no Accessibility).
   - Checkpoint: each state seen on screen in the dev app, and the pill still never takes focus.
6. **The rest.**
   - The scratchpad, My actions and first-run Setup.
   - Checkpoint: no window still has the old blue or the old fonts.
7. **Dark mode.**
   - The dark tokens, chosen side by side with the light mockups, and checked for contrast.
   - Checkpoint: every window in dark mode, with text at 4.5:1 or better.
8. **Docs and release.** This doc's Progress, CLAUDE.md, the README, the beta guide (Dictations moved to the menu bar and window), `THIRD_PARTY.md`, then a release.

## Open questions

- **A shortcut for Dictations.** The mockup shows ⌥⌘D in the menu. A menu shortcut only works while the menu is open, so it's only worth it as a global shortcut, and that's one more key taken from every app. Leaving it out is the default.
- **Polished dictations.** The Dictations window could mark the ones Polish tidied. `dictations.json` would need a `polished` field; older entries would have none.
- **The app and menu bar icons.** They aren't in the mockups. Redrawing them to match (an oxblood mark on paper) could be its own small step.
- **Milestone 7's release.** It's still to come. Releasing 7 first keeps dictation's release small; holding it to ship with this milestone means testers see the new look once.

## Out of scope for this milestone

- Restyling the menu bar menu, notifications or the macOS title bar (they stay native).
- New features beyond the Dictations window and the pill's states.
- Themes or a choice of accent colour in Settings.

## Progress

- 2026-12-18: planned. The look was chosen from three directions (Paper notebook, Studio, Calm glass) and a blend: Paper notebook throughout, Studio's meeting body (the mono date line, the waveform coloured by speaker), and oxblood rather than a brighter red. Mockups of the notes window, Settings and the Dictations window are on the canvas.
- 2026-12-18: step 0 built. `styles.css` opens with the tokens as CSS variables (`--paper`, `--oxblood`, `--serif`, `--mono` and the rest), light only, and seven voice colours: the mockup's three plus four more in the same muted family, with no red, so no voice is mistaken for your own oxblood. These are for bars and dots; voices as text on paper need darker shades for 4.5:1, chosen in step 1. Newsreader (normal and italic, weight and optical size axes) and JetBrains Mono, Latin and Latin Extended, are in `app/src/fonts/` (about 520 KB from Fontsource 5.3.1, with their licences), loaded by `fonts.css`. Credited in `THIRD_PARTY.md`, with the OFL text, and in About. Nothing uses the variables yet, so the app looks as before until step 1.
- 2026-12-18: step 1 built. The notes window is on paper: the sidebar has search on an underline, italic day headings ("Thursday, 18 December"), meetings in the serif with first names under them, the selected one on a paper card, and a Record button at its foot (`recording_phase` and `toggle_recording` in `recorder.rs`, a `recording-phase` event from `refresh_tray`), outlined in ink and oxblood while recording. The meeting has the oxblood mono date line (`dateLine` in `dates.ts`), the serif title, "With …" in italic, tabs underlined in oxblood (hidden when empty), and its buttons as a quiet line of words with Delete in oxblood. The notes are set in the serif with ink headings and oxblood ticks; their own `# title` is hidden (still copied), and who wrote them is a line at the foot. Transcript, Who's who and My bullets follow, with darker voice shades for text (`--voice-N-text`, 4.8:1 on paper, 4.5:1 on the sidebar). The title bar is see-through for this window (`TitleBarStyle::Overlay`, a drag strip, `core:window:allow-start-dragging`). Light only: in dark mode the window stays on paper until step 7. Seen in the dev app with a real meeting.
- 2026-12-18: step 2 built. `notes transcribe` writes `waveform.json` (`Waveform.swift`): up to 300 bars of at least half a second, each with a level and who talked most in it. Who talked comes from the transcript's times, not the sound, so the call echoing in your mic isn't you: `Me` lines are you, and `Others` lines go to the voice the transcript puts them to. A voice is kept as its number, not its name: `store` (`waveform.rs`) looks the name up in `speakers.json` when the meeting is shown, so a voice named later in Who's who shows under its name with no new waveform. Levels are against each track's usual loudness when that speaker talks (its 90th percentile), as your mic and the call are recorded at very different levels, with a square root so quiet stretches still show. `notes waveform <session>` makes one for an older meeting; the app runs it when such a meeting is opened and before its audio is deleted (`waveform.rs` in the app). The viewer draws it between the title and the buttons, slim (20px, a bar every 6px, each the average level of its stretch; hover for who and when), with a one-line key: Me in oxblood, the three who talked most in their Who's who colours, and "+N more" to show everyone; the other side is grey when its voices weren't told apart. A first version with every name in the key took three lines on a 16-voice call, so the key was cut down. Tests: `WaveformTests` (8) and `store`'s (4). Made in under a second for a 44-minute group call.
- 2026-12-18: step 3 built. Settings and Setup are on paper, with the paper running up under a see-through title bar like the notes window (a drag strip in `Settings.tsx`'s `Head`): a tinted strip with "Settings" in the serif, tabs underlined in oxblood and an oxblood dot on Setup when a check fails. The grey cards are gone: rows sit between hairlines under serif headings in ink, switches are oxblood, your name is on an underline in the serif, the days box is mono, buttons are outlined pills in ink, hotkeys are shown as keys, and the vocabulary is a full-width box on lined paper. Setup's checks and Claude's connections use the same rows (a tick in ink, a cross in oxblood, amber for asking); About has the name in the serif and the version in oxblood. New tokens: `--field`, `--lined`, `--switch-off`. Nothing behaves differently; "Your dictations" waits for step 4's window. Seen in the dev app.
- 2026-12-18: step 4 built. Dictations is its own window (`Dictations.tsx`, 620×700, on paper under a see-through title bar), opened from Dictations in the menu bar (under My actions) and from the "Your dictations" panel at the bottom of Settings → Dictation. The Recent dictations submenu is gone. The window lists the last 20 by day (mono headings), each with its time in oxblood, the full text in the serif, a word count and Copy (which reads "Copied" for a moment); the newest sits on a tint with Copy filled. Search filters as you type, and Clear all asks first, then empties the list and deletes `dictations.json`. `history.rs` lost its menu and gained four commands (`open_dictations`, `list_dictations`, `copy_dictation`, `clear_dictations`) and a `dictations-changed` event, so a new dictation shows in the open window at once. `dictations.json` is unchanged. The window had to be added to the capability's windows for Clear all's dialog. No shortcut for Dictations, as the open question defaulted. Seen in the dev app.
- 2026-12-18: step 5 built. The pill is on paper: a capsule outlined in ink, with what's been heard on a paper card above it in the italic serif. Listening is an oxblood dot and bars; Writing… (a pen and the italic serif) covers transcribing and polishing; then the pill stays up for a moment to say how it ended. Pasted is filled in ink with a tick (0.9 s). Copied ⌘V means there was no Accessibility, so the text was left on the clipboard (2.5 s, and the notification still says how to turn it on). An error shows "Couldn't dictate" in oxblood with its message on the card (4 s, and still as a notification). `dictation.rs` sends these as a pill-only status (`Shown`), so the tray and the hotkey's state still have three states. Pasted or Copied is decided before pasting (`paste::can_paste`), because pasting waits half a second to put your clipboard back. `pill::hide_after` counts showings, so a new dictation started while the last one's result is up isn't hidden. The pill still never takes focus.
- 2026-12-18: step 6 built. The scratchpad is on paper under a see-through title bar, with Recording, a slowly pulsing oxblood dot and the clock in mono sitting beside the traffic lights. The meeting is in the serif in ink with Change in oxblood, bullets have their times in oxblood mono and their words in the serif, between hairlines, and the next bullet is typed on an underline. My actions has the meeting in the serif with its day in mono, each task in the serif between hairlines, done ones struck through in the line colour. The app's defaults are on paper too: the root's colours, `.muted` as the muted colour rather than faded, the oxblood accent for any native control, and an oxblood focus ring. No old blue, red or system grey is left in `styles.css`. First-run Setup shares Settings' code, so it was done in step 3.
- 2026-12-18: step 7 built. Dark mode is the same tokens under `prefers-color-scheme: dark`: a warm lamplit paper (`#221d17`, the sidebar darker, fields lighter) rather than grey, cream text, a pale green ink and a lighter oxblood (`#dd7f70`). Each voice has one lighter shade for both bars and text. Contrast, checked for every text colour on paper, the sidebar and fields: text 12:1 and up, muted 6.5:1, ink 8.5:1, oxblood 5.4:1 on fields and 5.9:1 on paper, voices 6:1 and up. The fills with paper-coloured text on ink or oxblood (Pasted, the Record button, filled Copy) turn light with dark text, at 5.8:1 or better. The windows' `color-scheme: light` overrides are gone; the root says `light dark`, so native controls and scrollbars follow. The shadows use a `--shadow` token, so `styles.css` has no raw colour outside the tokens. Settings → General → Appearance has a Look of System, Light or Dark (`appearance` in `settings.json`, "system" by default): the app sets its own appearance (`set_theme` in `settings.rs`, at launch and on save), and the webviews' `prefers-color-scheme` follows, so the title bars and native controls change with the paper. It's light or dark only, not themes, which stay out of scope.
- 2026-12-18: step 8's docs done. The README (the look, the Dictations window, this doc in the list), the beta guide (Dictations moved from a submenu to its own window, the pill's states, the new look in "Coming from 1.1.0?") and CLAUDE.md. `THIRD_PARTY.md` and About already credit Newsreader and JetBrains Mono, since step 0, and nothing else new is passed on. The release is left: it would be 1.2.0, carrying milestone 7's dictation too, as 7 was never released on its own.
- 2026-12-18: 2.0.0 released, with milestone 7's dictation: a new major version for the new look and dictation together, rather than 1.2.0. Its clean-install check is left.
