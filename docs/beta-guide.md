# Minutely beta: getting started

Minutely writes meeting notes for you, without a bot joining the call. It records your microphone and the call's sound on your Mac, turns them into a transcript on your Mac, and asks Claude to write the notes.

This is a beta, so a couple of things are rougher than a finished app: macOS warns you about it when you first open it, and updates are by hand. Both are covered below.

## What you need

- A Mac with Apple silicon (M1 or later).
- About 2 GB of free space, for the speech model.
- Claude Code, signed in with your company account. If you don't have it, install it from https://claude.com/claude-code, then run `claude` in Terminal and log in with `/login`.

## What stays on your Mac

- **Audio never leaves your Mac.** Recordings are kept for 7 days (you can change that in Settings), then deleted. Transcripts and notes are kept.
- **The transcript goes to Claude**, through your own Claude Code, to write the notes. Nothing else is sent anywhere.
- Notes are saved as files in `Documents/Meeting Notes`.

**Tell people on the call that you're recording**, the same as you would with Teams' own recording.

## Install

You'll get a file called `Minutely-<version>.dmg`. Apple hasn't checked this beta yet, so macOS blocks it twice: first the dmg, then the app. Each time, you allow it once in System Settings.

1. Double-click the dmg. macOS says **"Minutely-….dmg" Not Opened. Apple could not verify … is free of malware**. Click **Done** (not Move to Bin).
2. Open **System Settings → Privacy & Security** and scroll down to **Security**. Next to the message about the dmg, click **Open Anyway**, then enter your password. The dmg opens.
3. Drag **Minutely** onto **Applications**.
4. Open Minutely from your Applications folder. macOS blocks it the same way: click **Done**, then **Open Anyway** again in Privacy & Security.
5. You can eject the dmg and delete it.

Always open Minutely from Applications, not from the dmg.

## First-run setup

A **Welcome to Minutely** window opens.

- **Your name**: used in the notes instead of "Me".
- **Notes folder**: where notes are saved. The default is fine.
- **Launch at login**: leave it ticked, so Minutely is always in the menu bar ready to record.

Under **Checks**, each item should end up with a tick:

| Check | What to do |
| --- | --- |
| Microphone | Click **Allow…** and allow it when macOS asks, or wait until your first recording. |
| System audio | Nothing yet. macOS asks the first time you record. |
| whisper-cli | Nothing. It comes with Minutely. |
| Whisper model and Voice detection model | Click **Download the models**. It's about 1.6 GB and takes a few minutes. You can close the window while it downloads. |
| Claude Code | It should say **Logged in**. If not, see "What you need" above. |
| Notes folder | Nothing, unless you chose a folder Minutely can't write to. |

Then click **Start using Minutely**. If something still needs fixing, the button says **Finish later**, and the menu shows **⚠️ Finish setup…** until it's done.

## Recording a meeting

Minutely lives in the menu bar; it has no Dock icon.

1. When the call starts, click the menu-bar icon and choose **Start recording**, or press **⌘⇧R**.
2. **The first time**, macOS asks to let Minutely use the microphone and to record the computer's audio. Allow both: without the second one, only your side is recorded.
3. To jot something down during the call, choose **Open scratchpad**. Each line becomes a timestamped bullet the notes take into account.
4. When the call ends, choose **Stop** or press **⌘⇧R** again. If you forget, Minutely stops by itself after 10 minutes of silence.

A minute or two later you get a **Notes ready** notification. Click it to open the notes.

Things Minutely may tell you while recording:

- **No call audio**: nothing is coming from the call. That's fine if the others are just quiet. Otherwise check that the call plays through this Mac, and that Minutely is allowed under **System Settings → Privacy & Security → Screen & System Audio Recording**, in **System Audio Recording Only**.
- **Your mic isn't being recorded**: check the input in **System Settings → Sound → Input**. If it doesn't come back, stop and start the recording.
- **Nothing was heard**: the recording had no speech, so no notes were written.

## Your notes

Choose **Open notes** in the menu to see every meeting. You can search them, rename a meeting, delete one, copy the notes (they paste nicely into Teams), or write them again with another template.

Settings (**Settings…** in the menu) has the template, which Claude model writes the notes, the hotkey and how long audio is kept.

### Asking Claude about past meetings (optional)

Under **Settings → Claude**, click **Add** next to Claude Desktop or Claude Code. Then you can ask Claude things like "what did we decide about the rollout last week?" and it searches your notes. Restart Claude Desktop, or start a new Claude Code session, after adding it.

## When something goes wrong

If notes fail, you get a notification and the menu shows **⚠️ Notes failed…**. The meeting's audio is kept, and you can try again from the notes window.

To report a problem:

1. Open **Settings…** and click **Collect logs** at the bottom. A folder opens in Finder.
2. Send that folder along with a sentence on what happened.

That folder has no audio, transcripts, bullets or notes. It does contain your Mac's username, your microphone's name and the names of the apps whose sound was recorded.

## Feedback

Please keep a running list of anything that got in your way or confused you, however small, and send it over. Don't paste meeting content in it; describe what happened instead.

## Updating

There's no automatic update yet. When you get a new dmg:

1. Choose **Quit Minutely** in the menu.
2. Open the new dmg and drag Minutely onto Applications. Choose **Replace**.
3. Open Minutely from Applications.

macOS blocks the dmg and then the app again, just like the first install, so you'll click **Open Anyway** twice. Your settings, notes and permissions are kept.
