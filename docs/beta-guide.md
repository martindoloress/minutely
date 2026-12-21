# Minutely beta: getting started

Minutely writes meeting notes for you, without a bot joining the call. It records your microphone and the call's sound on your Mac, turns them into a transcript on your Mac, and asks Claude to write the notes.

It can also type for you: hold a key, speak, and what you said is typed wherever the cursor is, in any app. See **Dictation** below.

This is a beta, so a couple of things are rougher than a finished app: macOS warns you about it when you first open it, and updates are by hand. Both are covered below.

## What you need

- A Mac with Apple silicon (M1 or later).
- About 2 GB of free space, for the speech models.
- Claude Code, signed in with your company account. If you don't have it, install it from https://claude.com/claude-code, then run `claude` in Terminal and log in with `/login`.
- For meeting titles and names from your calendar (optional): Claude's **Microsoft 365** connector, connected in the same account. In claude.ai, open **Settings → Connectors** and connect Microsoft 365.

## What stays on your Mac

- **Audio never leaves your Mac.** Recordings are kept for 7 days (you can change that in Settings), then deleted. Transcripts and notes are kept.
- **The transcript goes to Claude**, through your own Claude Code, to write the notes. With the calendar on, Claude also reads your Outlook calendar through the Microsoft 365 connector, to find the meeting's title and who was invited. Nothing else is sent anywhere.
- **Dictation happens on your Mac too.** Its audio is never saved. The text of your last 20 dictations is kept on your Mac, for the **Dictations** window. Only with **Polish with Claude** on does the text go to Claude.
- **Telling voices apart happens on your Mac too.** Minutely doesn't keep voiceprints, so it can't recognise anyone from one meeting to the next.
- Notes are saved as files in `Documents/Meeting Notes`.

**Tell people on the call that you're recording**, the same as you would with Teams' own recording. Nothing in Teams shows them that Minutely is running, so it's up to you: "I'm taking notes with a tool that records on my laptop, is that OK with everyone?" That matters most with **Start automatically** on, when recording begins as soon as you join. The rules on recording calls, and on sharing what was said, differ between states and countries. If someone isn't happy with it, stop the recording.

## Install

Download `Minutely-<version>.dmg` from the latest release (https://github.com/martindoloress/minutely/releases/latest), or use the copy you were sent. Apple hasn't checked this beta yet, so macOS blocks it twice: first the dmg, then the app. Each time, you allow it once in System Settings.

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
- **Open at login**: leave it on, so Minutely is always in the menu bar ready to record.

Under **Checks**, each item should end up with a tick:

| Check | What to do |
| --- | --- |
| Microphone | Click **Allow…** and allow it when macOS asks, or wait until your first recording. |
| System audio | Nothing yet. macOS asks the first time you record. |
| whisper-cli | Nothing. It comes with Minutely. |
| Whisper model and Voice detection model | Click **Download the models**. It's about 1.6 GB and takes a few minutes. You can close the window while it downloads. |
| Speaker separation model (optional) | The same button downloads it (21 MB). It tells the people on a group call apart. Without it, everyone else is `Others` in the transcript. |
| Read names from Teams (optional) | Click **Allow…**, then turn on Minutely in the **Accessibility** list. While recording, Minutely notes whose tile Teams lights up as speaking, and uses that to put names in the transcript. It only reads Teams' window: it never clicks or types, and nobody in the call sees anything. Dictation needs the same permission to type for you. |
| Claude Code | It should say **Logged in**. If not, see "What you need" above. |
| Calendar (optional) | It says **Microsoft 365 connected** if you set up the connector. See "What you need" above. |
| Notes folder | Nothing, unless you chose a folder Minutely can't write to. |

Then click **Start using Minutely**. If something still needs fixing, the button says **Finish later**, and the menu shows **⚠️ Finish setup…** until it's done.

## Recording a meeting

Minutely lives in the menu bar; it has no Dock icon.

1. When the call starts, click the menu-bar icon and choose **Start recording**, or press **⌘⇧R**.
2. **The first time**, macOS asks to let Minutely use the microphone and to record the computer's audio. Allow both: without the second one, only your side is recorded.
3. To jot something down during the call, choose **Open scratchpad**. Each line becomes a timestamped bullet the notes take into account.
4. When the call ends, choose **Stop** or press **⌘⇧R** again. If you forget, Minutely stops by itself: a few seconds after you leave a Teams call, or after 10 minutes of silence for anything else. Until it stops, your mic is still being recorded.

A minute or two later you get a **Notes ready** notification. Click it to open the notes.

### Teams calls and your calendar

With the Microsoft 365 connector connected, Minutely uses your Outlook calendar:

- **When you join a Teams call**, a notification asks you to record it, named after the calendar meeting when there is one. Click **Record**. The first time, allow Minutely's notifications when macOS asks.
- **The menu's Meetings** list shows today's meetings and who's invited. **Sync calendar** refreshes it.
- **The notes** take the meeting's title and use the names of the people invited. The scratchpad shows which meeting it picked, with **Change** if it's the wrong one.
- **A call that isn't the meeting** isn't given its title. A call you place or answer in Teams has no Join screen, so it isn't taken for the meeting on at the time, and if nobody Teams showed on the call was invited, the meeting comes off before the notes are written. An event that lasts all day is never picked by itself. Both checks need Accessibility. If one gets it wrong, **Sync with calendar** in the notes window puts the meeting back.
- **Start automatically** (off unless you turn it on, in **Settings → Calls**): joining a Teams meeting that's on your calendar starts recording without asking, and a notification reminds you to tell everyone, with **Stop**. Stopping within 30 seconds keeps nothing. Calls that aren't on the calendar still ask.

- **Stop when the call ends** (on unless you turn it off, in the same place): the recording stops about 5 seconds after you leave the Teams call, or 30 if Minutely can't tell that you left (it needs Accessibility for that). If you rejoin after it has stopped, you're asked again and it's a new recording.

To stop using the calendar, turn off **Use my calendar** in **Settings → Calls**. To stop the prompts, turn off **Ask to record when I join** there.

### Getting names right

On a group call, Minutely tells the voices apart, then works out whose they are from Teams. For that to work:

- **Keep Teams in gallery view**, and don't minimise it or cover it with other windows for the whole call.
- **You can still share your screen or switch windows.** Minutely only needs to see each person speak for a few seconds at some point in the call. Someone who only speaks while you're sharing may be left without a name.
- **People sharing one meeting-room microphone** usually come out as one voice, under the room's name.
- **People who sound alike** can be heard as one voice. When Teams shows who was talking, Minutely splits them up again. A few short lines may stay as `Speaker N`.

Names only come from Teams when Teams is in English. Where Teams doesn't give a name, Minutely can also use what was said, such as someone introducing themselves. For anyone still missing it makes its best guess from the whole conversation and the invite list, before it writes the notes. With nothing to go on, it leaves the voice as `Speaker 1`, `Speaker 2` and so on.

Things Minutely may tell you while recording:

- **No call audio**: nothing is coming from the call. That's fine if the others are just quiet. Otherwise check that the call plays through this Mac, and that Minutely is allowed under **System Settings → Privacy & Security → Screen & System Audio Recording**, in **System Audio Recording Only**.
- **Your mic isn't being recorded**: check the input in **System Settings → Sound → Input**. If it doesn't come back, stop and start the recording.
- **Nothing was heard**: the recording had no speech, so no notes were written.

## Your notes

Choose **Open notes** in the menu to see every meeting. You can search them, rename a meeting (click its title), delete one, copy the notes (they paste nicely into Teams), or write them again with another template.

### My actions

**My actions**, at the top of the list and in the menu, gathers the tasks the notes say are yours, from every meeting. Tick one when it's done; **Show done** brings the ticked ones back. Click a meeting's title to open its notes.

- The ticks are kept in the notes themselves, so you'll see them there too, and they stay when the notes are written again. If a task comes back worded very differently, you may have to tick it again.
- A task is yours when its owner is **your name in the notes** (in Settings). One that's missing is probably under another name: change the owner in the notes with **Open in editor**.

### Who's who

When a group call has voices without a name, the **Notes ready** notification says so ("2 voices unnamed. Who's who?"). It also says when names are guesses ("3 names are guesses. Are they right?"). Click it, or open the meeting and choose the **Who's who** tab.

1. Each voice has a card. A name marked **Guess** comes with the reason for it. Open **What they said** to see a few of its lines. **▶ Play** plays about 5 seconds of it, out loud, while the meeting's audio is still kept.
2. Pick who it is from the list, or choose **Type a name…**. If one person was split into two voices, choose **Same person as**. If a name is wrong and you don't know whose voice it is, choose **Not known**.
3. Click **Confirm names** if the guesses are right, or **Save** if you changed something. The transcript gets the names straight away. If a name changed, Minutely then asks whether to write the notes again: that replaces the notes, including any changes you made to them.

Names you pick always win over the ones Minutely found. Please check the automatic ones too: a wrong name is the most useful thing you can report.

To stop this, turn off **Tell speakers apart** or **Read names from Teams** in **Settings → Calls**.

## Dictation

Dictation types what you say into any app: a Slack or Teams message, an email, a Claude prompt. It's off until you turn it on.

1. Open **Settings…**, go to the **Dictation** tab and turn on **Dictation**.
2. Click where you want the text, hold **⌥Space** (Option and Space), speak, and let go. A second or so later, the text is typed in.
3. **The first time**, macOS may ask to let Minutely use the microphone. To type for you, Minutely needs **Accessibility**, the same permission as **Read names from Teams** in Setup. Without it, the text is put on the clipboard and a notification says to press **⌘V**.

While you hold the key, a small pill at the bottom of the screen you're typing on shows that it's listening, with a dark red dot and bars that move as you speak. The words appear above it as you go, so you can check them, and it says **Writing…** while it finishes. Then it says **Pasted** for a moment, or **Copied ⌘V** if Minutely can't paste for you and you need to press ⌘V yourself. If something goes wrong, the pill says so. After the paste, whatever you had copied before is put back on the clipboard.

- **Hands-free:** press **⌥Space** twice quickly, then speak for as long as you like and press it once more to finish.
- **Cancel:** press **Esc** while it's listening. Nothing is typed.
- **A quick tap** does nothing, so brushing the key is harmless.
- **The first dictation after a while** takes a few seconds longer, while the speech model loads; the words above the pill only start once it has. It stays loaded for 10 minutes after each dictation.
- **Dictations**, in the menu, opens a window with your last 20, newest first. Search them, or click **Copy** on one to copy it again, for example if it went into the wrong window. **Clear all** empties the list, after asking. **Your dictations** at the bottom of the **Dictation** tab opens the same window.
- **Not during a meeting recording.** The key shows a notification instead; stop the recording to dictate.

In the **Dictation** tab you can also:

- **Change the hotkey**, if **⌥Space** is taken by another app (some launchers and input sources use it).
- **Turn off Show words as you speak**, to see just the bars.
- **Add names and terms** under **Vocabulary**, one a line: colleagues' names, product names, acronyms. They're then spelled the way you wrote them.
- **Turn on Polish with Claude.** Claude removes "um"s and false starts, keeps only your correction when you change your mind ("Tuesday, no, Wednesday"), fixes punctuation and misheard names, and otherwise leaves your words alone. It adds about 3 seconds, and the text goes to Claude. If Claude is slow or unavailable, the text is typed as heard.

It can't type into password fields: macOS doesn't allow it.

## Settings

**Settings…** in the menu has five tabs:

- **General**: your name in the notes, opening at login, the hotkey, how long audio is kept, the notes folder, the template, which Claude model writes the notes, and the look: System (as your Mac is), Light or Dark.
- **Calls**: the calendar, what happens when you join and leave a Teams call, and who said what.
- **Dictation**: dictation, its hotkey, the words shown as you speak, Polish and your vocabulary.
- **Setup**: the permissions, downloads and Claude connection Minutely needs. A red dot means something there needs fixing.
- **About**: the version, credits and **Collect logs**.

### Asking Claude about past meetings (optional)

Under **Ask Claude about your meetings** in **Settings → Setup**, click **Add** next to Claude Desktop or Claude Code. Then you can ask Claude things like "what did we decide about the rollout last week?" and it searches your notes. Restart Claude Desktop, or start a new Claude Code session, after adding it.

## When something goes wrong

If notes fail, you get a notification and the menu shows **⚠️ Notes failed…**. The meeting's audio is kept, and you can try again from the notes window.

To report a problem:

1. Open **Settings…** and click **Collect logs** in the **About** tab. A folder opens in Finder.
2. Send that folder along with a sentence on what happened.

That folder has no audio, transcripts, bullets, notes or dictations. It does contain your Mac's username, your microphone's name and the names of the apps whose sound was recorded.

## Feedback

Please keep a running list of anything that got in your way or confused you, however small, and send it over. Don't paste meeting content in it; describe what happened instead.

For dictation, say which app you were typing into, roughly how long you spoke and how long the text took. A word it keeps getting wrong is worth reporting, or adding to your vocabulary.

For a wrong or missing name, say which Teams view you were in (gallery or speaker), whether anyone was sharing their screen, and whether anyone was in a meeting room. Leave out who it was and what they said.

## Updating

There's no automatic update yet. New versions are on the releases page (https://github.com/martindoloress/minutely/releases). When you get a new dmg:

1. Choose **Quit Minutely** in the menu.
2. Open the new dmg and drag Minutely onto Applications. Choose **Replace**.
3. Open Minutely from Applications.

macOS blocks the dmg and then the app again, just like the first install, so you'll click **Open Anyway** twice. Your settings, notes and permissions are kept.

**Coming from 1.1.0?** Minutely has a new look, on paper, and follows your Mac's dark mode, unless you choose Light or Dark in **Settings → General**. Dictation is new, and off: turn it on in **Settings → Dictation** (see **Dictation** above). If you haven't already allowed Accessibility for **Read names from Teams**, do it in the **Setup** tab, so dictation can type for you.

**Coming from 1.0.0?** Do the 1.1.0 step above too. The setup window doesn't open again, so do these once:

1. Open **Settings…** and go to the **Setup** tab. Click **Download** to get the speaker separation model (21 MB).
2. Next to **Read names from Teams**, click **Allow…** and turn on Minutely in the Accessibility list.
3. For meeting titles and names from your calendar, connect Microsoft 365 as in "What you need" above.
