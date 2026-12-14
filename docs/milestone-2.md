# Milestone 2: Notes from the CLI

Plan for milestone 2 of [scope.md](scope.md). Builds on the `notes` CLI from [milestone 1](milestone-1.md).

**Goal:** after a recording, send the transcript and a template prompt to the user's installed Claude Code (`claude -p`) and save the result as one Markdown file per meeting.

**Done when:** you'd paste the notes into Teams without editing much, judged on at least three real meetings.

## Shape of the code

Add to the existing Swift CLI rather than starting a new tool. The prompt building is small and the templates are plain files, so both port easily to the Rust core in milestone 3.

```
capture/Sources/notes/
  Notes.swift             # template loading, prompt assembly, claude -p runner, output files
templates/
  default.md              # the notes template: a plain Markdown prompt
eval/
  transcripts/*.txt       # synthetic test transcripts (no real meeting data in the repo)
  checklist.md            # what a good set of notes must get right
```

New commands:

- `notes summarise <session> [--template name] [--model name]` runs Claude Code and writes the notes.
- `notes prompt <session> [--template name]` prints the full prompt. Use it for debugging, and as the Copy for Claude fallback: `notes prompt <session> | pbcopy`.
- `notes stop` runs `summarise` automatically after transcription.

## Output

- **In the session folder:** `notes.md` (the notes only) and `claude.json` (Claude Code's raw JSON result, useful for timing and errors).
- **In the notes folder:** one file per meeting, default `~/Documents/Meeting Notes/2026-12-15 1000 Standup.md`, overridable with `MINUTELY_NOTES_DIR`.
  - The file has a small YAML header (date, duration, session, template, model), then the notes, then the full transcript, as scope.md specifies.
  - The title comes from the first heading Claude writes. If there isn't one, it falls back to the date and time.
  - Re-running `summarise` overwrites the same file, so you can iterate on a template without piling up copies.

## How Claude Code is called

```
cd <session dir> && claude -p \
  --tools "" --strict-mcp-config --setting-sources "" \
  --no-session-persistence --output-format json --model <model> \
  --append-system-prompt "<fixed rules>"   < prompt.txt
```

- **No tools and no MCP servers.** Claude only reads the prompt and writes text, so it can't touch files or the network.
- **Running from the session folder** keeps any repo `CLAUDE.md` out of the prompt.
- **The prompt is sent on stdin,** so long transcripts don't hit argument-length limits.
- **Not `--bare`.** `--bare` never reads OAuth or the keychain, so it can't use your claude.ai seat.
- **`--setting-sources ""`** loads no user or project settings, so user-level hooks (such as Orca's) don't fire, and the login still works (checked in step 1).
- **Time limit.** Kill the process after 5 minutes.
- **Reading the result.** Parse the JSON output and use its `result` and `is_error` fields.
- **No API key** anywhere in the app or the repo. Auth stays inside Claude Code.
- **Model.** Default to `sonnet` and compare it against `opus` during evaluation (step 6).

**Size:** a 30-minute call is roughly 5,000 words, about 7,000 tokens. Even a 2-hour meeting fits in one request, so no chunking is needed.

## The template (`templates/default.md`)

The prompt is built from three parts:

1. **Fixed rules** (in the code, the same for every template):
   - "Me" is the user, and "Others" can be several people.
   - Use people's names only if someone says them.
   - Never invent facts, owners or dates.
   - Whisper makes mistakes, so read past obvious mis-hearings.
   - Ignore lines duplicated by echo.
   - Output Markdown only.
2. **The template body**, which sets the sections:
   - A title line (`# …`).
   - Summary: 3 to 5 bullets.
   - Decisions.
   - Action items, each with an owner and a due date if one was said.
   - Open questions.
   - Every decision and action item cites the transcript timestamp it came from, for example `[00:12:40]`, so you can check it.
3. **The data:** the transcript, plus `bullets.md` from the session folder if it exists.
   - `bullets.md` is where the scratchpad from milestone 3 will save your notes. It can be written by hand for now, so the "expand my bullets" idea can be tested early.

Templates are looked up first in `~/Library/Application Support/Minutely/templates/`, so you can edit your own, and then in the bundled `templates/` folder.

## Steps, each with a checkpoint

1. **Headless Claude Code check.** Run the command above from a subprocess on a short synthetic transcript.
   - Confirm it uses your seat login, has no tools, and that no hooks or CLAUDE.md content get in.
   - Write down what the JSON output contains and how long the call takes.
   - Checkpoint: Markdown notes come back in under a minute, with no permission prompts.
2. **Template and prompt.** Add `templates/default.md`, the template loader and `notes prompt`.
   - Checkpoint: pasting the printed prompt into claude.ai by hand gives sensible notes. This is the fallback path, proven first.
3. **`notes summarise`.** Run Claude Code, parse its JSON, and write `notes.md`, `claude.json` and the meeting file.
   - Errors to handle:
     - `claude` isn't installed.
     - Claude Code isn't logged in.
     - `is_error` is true.
     - The call times out.
   - Every error prints the fallback hint (`notes prompt <session> | pbcopy`) and leaves the transcript where it is.
4. **Chain into `notes stop`.** Print the path of the notes file at the end.
   - If notes generation fails, the transcript and the stop itself still succeed.
5. **Synthetic test set.** Write 3 or 4 made-up transcripts in the milestone 1 format:
   - A standup.
   - A planning call with clear decisions and owners.
   - A messy call with Whisper mistakes, echo duplicates and no clear outcome, to check that nothing gets invented.
   - Write `eval/checklist.md` with the expected decisions and action items for each.
   - Checkpoint: all of them pass the checklist with the default template.
6. **Tune the template.** Iterate on wording, length and section order using the test set.
   - Compare `sonnet` and `opus` on quality and speed.
   - Keep the changes in git so you can see what helped.
7. **Real meetings (when you're ready).** Run `summarise` on three of your own recorded meetings and note what you had to edit before pasting into Teams.
   - Those edits are the input for the next template change.
   - This step is the done check, and it depends on milestone 1's real-call testing.

## Risks to watch

- **Invented content.** Plausible action items or owners that nobody actually said. The fixed rules, the timestamp citations and the messy test transcript are there to catch this.
- **Names.** Two tracks only give Me and Others, so owners on the Others side are often unknown. Accept "Others" or "unassigned" rather than a guessed name.
- **Echo duplicates** from calls taken without headphones can make Claude read the same point as two separate items. The rules tell it to ignore repeated lines; real dedupe is a later problem.
- **Claude Code changes.** `claude -p` flags and the JSON shape can change between versions. Keep the invocation in one function and log the version into `claude.json`.
- **Seat limits.** Each meeting uses your Claude usage. Note the cost and usage figures from the JSON output so heavy days don't surprise you.
- **Data leaves the laptop** at this step: the transcript goes to Claude through the company-approved account, as scope.md decides. Audio never leaves.

## Out of scope for this milestone

UI, the scratchpad window, notifications, the search index, a choice of templates beyond the default (the mechanism is there; more templates come later), the MCP server and Windows.

## Progress (2026-12-14)

Steps 1 to 6 are done on synthetic data. Step 7 waits for real recordings.

- **Step 1 findings** (Claude Code 2.1.346):
  - The seat login works headless, with no tools, no MCP servers and no permission prompts.
  - Without `--setting-sources ""`, every run fired the user's hooks: SessionStart, UserPromptSubmit and Stop.
  - A short transcript takes 3 to 6 seconds.
  - The JSON output has `result`, `is_error`, `subtype`, `duration_ms`, `total_cost_usd`, `usage` and `modelUsage` (the resolved model, e.g. `claude-sonnet-5-5`).
  - Not logged in gives `is_error: true` with "Not logged in · Please run /login".
- **The fixed rules** are sent with `--append-system-prompt`. `notes prompt` prints them at the top, so the pasted fallback gets the same rules.
- **Extra env vars**, all for testing:
  - `MINUTELY_CLAUDE`: path to `claude`.
  - `MINUTELY_CLAUDE_TIMEOUT`: time limit in seconds.
  - `MINUTELY_TEMPLATES`: an extra templates folder.
- **`notes stop --no-notes`** skips Claude.
- **Re-runs replace the meeting file.** `meeting-file.txt` in the session remembers the last file, so a re-run whose title changes still replaces the old file rather than adding one.
- **Eval:**
  - `eval/run.sh [model] [template]` runs the four synthetic transcripts. Results go to the git-ignored `eval/results/`.
  - With the default template, sonnet and opus both pass `eval/checklist.md`.
  - Opus is a bit more thorough. For example, it lists other people's own tasks as action items.
  - Opus costs about twice as much (about $0.03 vs $0.015 per call, as usage) and is slower (5 to 10s vs 4 to 6s).
  - **Default stays sonnet.** Revisit on real meetings.
- **Template change:** both models first listed handover instructions as decisions. Defining what a decision is fixed it.
- **First real transcript** (a 40-minute Teams call, converted to Me/Others; kept out of the repo):
  - The notes took 8s and $0.08 of usage, and were close to pasteable.
  - Fixes made:
    - The note taker is named in the notes instead of "Me". The name comes from `MINUTELY_USER_NAME`, else the Mac account's first name.
    - One person's opinion no longer counts as a decision.
    - Timestamps must be copied from a transcript line, never estimated.
  - Still open:
    - Owners on the Others side are a guess at best.
    - A timestamp can point at a nearby line rather than the exact one.
    - Small logistics, such as who's away when, can be missed.
- **Default template is now topic-based** (after comparing with Granola's summaries):
  - Layout: a one or two sentence gist, then 2 to 5 topic sections, then decisions, actions and open questions.
  - The old layout, with fixed Summary, Decisions, Actions and Questions sections, is `--template brief`.
  - On the real transcript, the topic layout is about twice as long and captures more context. It needed a rule against guessing which of the Others said something.
- **Solo end-to-end test** (16 minutes: a Spotify podcast recorded with `--all`, plus a few lines spoken into the mic):
  - Capture ran with 0 errors, and the tracks stayed in sync to within 2 ms. Transcription took 40s.
  - `notes stop` made the notes by itself, in 9s.
  - Bug: on the quiet mic track, Whisper wrote "I'm going to go ahead and get started." every 30s and lost the real spoken lines.
    - Fix: voice activity detection (`--vad` with the Silero model, `MINUTELY_VAD_MODEL`). It brings back the real lines, and the podcast word count is unchanged.
    - Without the model, transcription still runs, but prints a warning with the download command.
  - Merged lines now break every 30s even when the same speaker keeps talking, so timestamps stay useful.
  - The transcript output is flushed before the status messages, so they no longer print in the middle of it when piped.
  - This stands in for milestone 1's 30-minute Teams call for now. It doesn't test Teams' own audio path.
