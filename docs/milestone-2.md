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
  --tools "" --strict-mcp-config --no-session-persistence \
  --output-format json --model <model> \
  --append-system-prompt "<fixed rules>"   < prompt.txt
```

- **No tools and no MCP servers.** Claude only reads the prompt and writes text, so it can't touch files or the network.
- **Running from the session folder** keeps any repo `CLAUDE.md` out of the prompt.
- **The prompt is sent on stdin,** so long transcripts don't hit argument-length limits.
- **Not `--bare`.** `--bare` never reads OAuth or the keychain, so it can't use your claude.ai seat. Step 1 checks whether user-level hooks and `~/.claude/CLAUDE.md` still leak in, and whether `--setting-sources` can turn them off without losing the login.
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
