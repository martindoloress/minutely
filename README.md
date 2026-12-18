# Minutely

Meeting notes without a bot joining the call. Minutely sits in the macOS menu bar, records your mic and the call's sound on your Mac, transcribes them locally with [whisper.cpp](https://github.com/ggml-org/whisper.cpp), and has Claude write the notes through your own Claude Code.

- **Audio never leaves your Mac.** It's kept for 7 days by default, then deleted.
- **Only the transcript goes to Claude**, through `claude -p` on your signed-in account. There are no API keys anywhere.
- **It knows who said what.** On group calls it tells the voices apart on your Mac and names them from Teams, and you can fix any it misses.
- **It types for you, too.** Hold ⌥Space, speak, and the text is typed at the cursor in any app, transcribed on your Mac.
- **Notes are plain markdown files** in `~/Documents/Meeting Notes/`, searchable in the app and, if you want, from Claude Desktop or Claude Code.

## Install

Download `Minutely-<version>.dmg` from the [latest release](https://github.com/martindoloress/minutely/releases/latest) and follow [docs/beta-guide.md](docs/beta-guide.md). In short:

1. You need a Mac with Apple silicon on macOS 14.4 or later, about 2 GB free, and [Claude Code](https://claude.com/claude-code) signed in.
2. The dmg isn't notarized, so macOS blocks it twice, once for the dmg and once for the app. Each time, click **Done**, then **Open Anyway** in System Settings → Privacy & Security.
3. Drag Minutely to Applications and open it from there.
4. In the Welcome window, click **Download the models** (about 1.6 GB), then **Start using Minutely**.

## Use

- **Start recording** from the menu bar, or press **⌘⇧R**. The first time, allow the microphone and system audio.
- **Open scratchpad** to jot bullets during the call; the notes take them into account.
- **Stop** (or **⌘⇧R** again) when the call ends. Minutely also stops by itself a few seconds after you leave a Teams call, or after 10 minutes of silence.
- A **Notes ready** notification appears a minute or two later. **Open notes** lists, searches, renames, regenerates and deletes meetings.
- **Who's who**, in a meeting, names the voices Minutely couldn't. Keep Teams in gallery view so it can name most of them itself.
- **My actions** gathers the tasks that are yours from every meeting. Tick them off as you go.
- **On Teams calls**, Minutely asks to record when you join. With Claude's Microsoft 365 connector, the notes take the meeting's title and attendees from your calendar.
- **Dictation**, once turned on in **Settings → Dictation**: hold **⌥Space**, speak and let go to type at the cursor. Press it twice for hands-free, and Esc cancels. The pill at the bottom of the screen shows the words as you speak. Add names and terms to the vocabulary so they're spelled right; **Polish with Claude** (off by default) tidies the text first. **Dictations** in the menu opens a window with the last 20, to search and copy again.
- **Settings → Setup → Ask Claude about your meetings** lets Claude Desktop or Claude Code search your past meetings through the bundled read-only MCP server, `minutely-mcp`.
- Every window is set on paper, in Newsreader and JetBrains Mono, and follows the Mac's light or dark mode, or the Look chosen in Settings → General.
- If something fails, **Settings → About → Collect logs** makes a folder to send. It has no audio, transcripts or notes.

Tell people on the call that you're recording.

## How it works

The app is a [Tauri 2](https://tauri.app) tray app (Rust + React) with four sidecars bundled inside it:

| Part | Where | What it does |
| --- | --- | --- |
| `notes` CLI | `capture/` (Swift) | Records the mic and system audio (Core Audio taps), transcribes, tells speakers apart with [FluidAudio](https://github.com/FluidInference/FluidAudio), writes notes with `claude -p`, runs the setup checks, downloads the models, and runs dictation (`notes dictate`) |
| `whisper-cli` | built by `app/scripts/build-whisper.sh` | Speech to text for meetings, from a pinned whisper.cpp release, with Silero voice detection |
| `whisper-server` | built by the same script | Speech to text for dictation: kept loaded on 127.0.0.1 while you dictate, stopped after 10 idle minutes |
| `minutely-mcp` | `crates/mcp` (Rust) | Read-only MCP server: `list_meetings`, `search_meetings`, `get_meeting` |

`crates/store` holds the settings, meeting files, audio retention and the SQLite FTS5 search index, shared by the app and the MCP server. Note templates are in `templates/`.

Data lives in `~/Library/Application Support/Minutely/`: `sessions/` (audio, transcript and bullets per meeting), `models/`, `settings.json`, `dictations.json` (the last 20 dictations, text only) and `index.sqlite`.

## Build from source

You need Xcode 26 or later (Swift 6.2), Rust, Node and `brew install cmake`.

```sh
cd capture && swift build              # the notes CLI on its own
cd app && npm install && npm run tauri dev   # the app, with all four sidecars
cargo test --workspace                 # store and MCP tests
```

The models aren't in the repo. `notes models --download`, or Download in the app, fetches them into `~/Library/Application Support/Minutely/models/` and checks their SHA-256.

The app is signed with an Apple Development certificate (`signingIdentity` in `app/src-tauri/tauri.conf.json`). Without a stable certificate, macOS asks for permissions again after every rebuild.

## Release

```sh
scripts/set-version.sh 0.2.0     # set the version everywhere, then commit
scripts/release.sh               # build, check and tag from a clean tree
git push origin v0.2.0
gh release create v0.2.0 target/releases/Minutely-0.2.0.dmg   # with notes and the SHA-256
```

`release.sh` builds the app and dmg, checks that every binary is signed by the same team, arm64, hardened, and links only system libraries, checks the copy inside the dmg too, then writes `target/releases/Minutely-<version>.dmg` and a local tag.

## Docs

- [docs/beta-guide.md](docs/beta-guide.md): the guide for testers.
- [docs/scope.md](docs/scope.md): the MVP scope.
- [docs/milestone-1.md](docs/milestone-1.md) to [docs/milestone-8.md](docs/milestone-8.md): how each milestone was planned and built, with the decisions made along the way. Milestone 8's mockups are on a private canvas, so its link won't open for you.
- `eval/`: synthetic transcripts and a checklist for testing note quality (`eval/run.sh`).

## Contributing

The repo is public, and `main` is protected: changes go in through a pull request, which needs an approving review before it can be merged. Fork the repo, make your change on a branch in your fork, and open a pull request against `main`. Please don't include real meeting transcripts, notes or recordings: the made-up ones in `eval/` are there for testing.

## Credits

The third-party models and code Minutely uses, with their licences, are in [THIRD_PARTY.md](THIRD_PARTY.md).
