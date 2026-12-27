# Auto Edit: plan

Drop in a raw recording, mark a section or press **Full video**, and Claude or Codex turns it into an edited video: story cuts, levelled audio, captions, and Blender animations.

Status: built on 26 December 2026 (`src-tauri/src/autoedit.rs` and the Auto block in `dist/index.html`). Line numbers below are from before the build.

Where the build differs from this plan:

- A cut with no quiet spot nearby lands on the quietest moment within 0.3 s. There is no extra fade.
- Whether every round has its rules and result is checked by the second AI pass only. Parts under 1.5 s are marked "very short", not blocked.
- The score check flags impossible jumps. It doesn't check that a round ends on a winning score.
- If the full mix clips, the report says so. Nothing is turned down, because Auto adds no music or effects.
- Cancel needed one small check inside `run_with_timeout` in `lib.rs`. Nothing else existing in Rust was edited.
- The extras in step 6 (AI sound effects, teaser, speaker names) aren't built.

Tested after building:

- On the 14.7-minute recording with Claude Sonnet: reading 21 s, screen 52 s, story 27 to 33 s. All three round results were read correctly after a fix for the winning point being on screen only briefly.
- With length set to "Let it decide", the cut kept 10 to 11 minutes. Set a length for a tighter edit.
- One Blender scoreboard rendered in 82 s and passed the checks. It used Segoe UI (Montserrat isn't installed) and came out with square corners.
- The page was tested in a browser with a stand-in backend. It has not yet been run inside the desktop app. Codex hasn't been tried.

## 1. What you get

- A new **Auto** button beside Edit, Color and Fusion.
- Its own screen, saved data, prompts and Rust file. Fusion's **Whole video** and **Manual** tabs stay exactly as they are.
- A normal, editable timeline at the end. Nothing is baked into one flat video.
- A **Go back to my version** button that keeps working after you save and reopen the project.

### Using it

1. Put the recording on the timeline and click **Auto**.
2. Click **Full video**, or click **Mark a section** and drag across the timeline.
3. Pick Claude or Codex, the model, and a target length (Auto, or a number of minutes). Optionally add player names, notes, and an animation guide.
4. Press **Start**. The first part should take about 5 minutes for a recording of around 15 minutes.
5. Look over the cut list. Every kept and removed part has a reason, and you can play it or switch it back. Press **Apply**.
6. Audio and captions go in straight away. You then see the animation list, and can edit or remove any of them before pressing **Make animations**.
7. Blender makes them one at a time, and each lands on the timeline when it finishes. You can leave it running.
8. Read the final report, fix what you like by hand, and export as usual.

A **Don't stop to ask me** switch skips both stops (steps 5 and 6). It is off by default, because a wrong story cut is much cheaper to fix before the animations are made.

## 2. What I tested on your recording

I used the 14.7-minute recording in the "roblox 1v1" project. The project was only read, never changed.

| Step | Time | Result |
|---|---|---|
| Pull out the audio | 1 s | OK |
| Word-by-word transcript | 14 s | 2,263 words, no speaker names, some mishearing |
| Loudness scan | 3 s | -17.9 LUFS, with peaks at +2.2 dB, which is already clipping |
| Level the audio | about 3 s, plus a final loudness step | -14.0 LUFS, peaks at -1.5 dB, loudness range down from 7.7 to 3.7, same length to the millisecond |
| Small stills, one every 6 s | 8 s | 147 stills |
| Find scene changes | 7 s | 21 found |
| AI picks the story cut (Claude Sonnet) | 50 s | 881 s down to 473 s in 22 parts, all valid and in order |
| AI reads the on-screen score | 31 s, including 6 s to make the images | Agreed with all 15 frames I checked by eye, within its 8-second step |

What this changed in the plan:

- **The transcript alone gets facts wrong.** From speech alone, the AI wanted a "Paul 1, Boxy 0" scoreboard at 2:37. On screen, that was only the first point of a first-to-5 round. The real results were Paul 5-0, Boxy 5-0, then Boxy 5-4. So the process has to read the screen before it writes any graphic.
- **Players swap sides and colours between rounds.** The AI could still tell them apart by the level number beside each portrait (55 and 53).
- **Removing silence isn't enough.** Only 72 of the 881 seconds are gaps longer than 1 second. The shortening has to come from story choices.
- **Transcript times aren't clean cut points.** Only 12 of 46 cut edges were already in a quiet spot, but 43 of 46 had one within 0.3 seconds. The app should move each cut to it.
- **Your voice, the players and the game share one audio track.** They can be levelled together, but not mixed separately. See section 8.

Not tested yet: how good the cut feels to watch, how the levelled audio sounds, finding the score box without being told where it is, Codex on any of these steps, and Blender with a RIVALS prompt.

## 3. How it works

The AI makes choices. The app does the timing, checks every answer, and makes the edits. The AI never gives raw cut times. It picks numbered transcript lines, and the app turns those into exact times. `sfxai.rs` already works this way for sound placement.

| Stage | Done by | Output |
|---|---|---|
| 1. Read the section | App | List of source clips and times |
| 2. Transcribe and measure | App | Numbered lines, quiet spots, loudness, scene changes, stills |
| 3. Read the screen | AI, looking at image sheets | Who is who, score timeline, rounds, key moments |
| 4. Choose the story | AI | Parts to keep, each with a reason |
| 5. Check the story | AI (second pass) and app rules | Corrected list and warnings |
| **Stop: review the cut** | You | |
| 6. Apply cuts and audio | App | New timeline section |
| 7. Captions | App times them, AI fixes spelling | Subtitle clips |
| 8. Plan the animations | AI | Up to 10, each with its proof |
| **Stop: review the animations** | You | |
| 9. Make the animations | AI in Blender, one at a time | Transparent clips on the timeline |
| 10. Final check | App and AI | Report |

### Stage 1: read the section

- Use the main video clips inside the range. Compound clips are opened with `leavesOf` (line 1732), so the clip setup in your real project works.
- Keep a map between timeline time and source time, including sped-up clips.
- If a clip can't be handled safely, say which one before anything starts.
- Overlays, sounds and subtitles already in the section stay by default and move with the cuts. A tick box lets you clear them instead.

### Stage 2: transcribe and measure

- Reuse `wordsOf` and its cache (line 2153).
- Group words into lines (L0, L1, ...) at sentence ends and pauses.
- Find quiet spots near every line edge, plus stretches where speech stops but the action is loud, so a silent kill isn't thrown away.
- Take stills straight from the source file with ffmpeg. Lit Studio's own timeline render plays in real time, so rendering a long video just for the AI to look at would add its full length in waiting.

### Stage 3: read the screen

- First look: find the score box, webcam, kill feed and player names from a few stills. If there's no score box, carry on without one.
- Then read the score from cropped sheets of 28 stills, and look again more closely around each change to get the exact moment.
- The app checks the result. Scores only go up by one, reset between rounds, and end at the winning score. Anything that breaks those rules is read again, then flagged.
- The areas covered by the webcam and score box are saved, so animations don't cover them.

### Stage 4: choose the story

The AI gets the numbered lines, the score timeline, scene changes, your notes, and the series files if the project has them (`project_brief`). It returns:

```json
{"keep":[{"from":"L0","to":"L5","beat":"hook","why":"Sets up the prize"}],
 "unsure":["The round 1 score is garbled in the speech"]}
```

What it is told to protect: the hook, who the players are, the stakes, each round's rules, the deciding fights, every round result, reactions, the winner and the reward. What it is told to remove: waiting, menus, repeated questions, and commentary that changes nothing. Order stays the same, apart from an optional short teaser at the start, which is off by default.

### Stage 5: check the story

App rules, no AI needed:

- Line numbers exist, are in order, and don't overlap.
- Every round has its rules and its result.
- The length is close to the target.
- No part is shorter than about 1.5 seconds, unless you allow it.
- Every cut moves to a quiet spot within 0.3 seconds and never lands inside a word. If there's no quiet spot, it gets a very short fade.

Then a second AI pass reads only the kept lines, as a viewer would, and reports anything that no longer makes sense. It may ask for lines to be added back, once.

### Stage 6: apply cuts and audio

**Cuts**

- Save the current timeline first (section 5).
- Remove the unwanted parts with `cutRanges(R, true)` (line 2814). It already closes the gaps, keeps picture and sound together, and moves sounds and subtitles.
- The whole thing is one undo step.
- `cutRanges` leaves backtrack music alone. For a full video, the music is trimmed to the new end. For a section, it is left alone and the report says so.

**Audio**

- Make a levelled copy of the source audio and point the audio clips at it. The original file isn't touched, and because the length is identical, everything stays in sync.
- Steps: cut low rumble, even out quiet and loud speech, light compression, bring to the target loudness, and limit peaks.
- Target is -14 LUFS with peaks no higher than -1.5 dB. A **Gentle / Normal / Strong** choice is there because strong levelling can make game noise swell when nobody is talking.
- Music and sound effects sit under the voice. The app then measures the full mix, and if it would clip, turns down only the clips it added. Export code isn't changed.

### Stage 7: captions

- Made from the same transcript with `subClips` (line 2134), using your project's caption style. The app-wide caption style isn't changed.
- The AI may fix spelling only (for example, "shoddy flair" to "shotty, flare"). It can't add, remove or re-time words, and the app rejects any answer that tries.
- A names list, from your notes and the screen, keeps player names spelled the same everywhere.
- Captions stay as normal Lit Studio subtitles, so they remain editable. They are the only moving text not made in Blender.

### Stage 8: plan the animations

Planned on the finished cut, so times are right the first time. Each one has:

- type, exact text, start and length, position, and why it helps
- **proof**: the transcript line or the score reading behind every name and number

A graphic with a number that doesn't match its proof is blocked. Your guide's types are used: rules, scoreboard, player card, winner, reward.

Limits: at most 10 by default, at least 8 seconds apart unless you change it, nothing over the webcam or score box, and nothing during a deciding kill.

### Stage 9: make them in Blender

**Strictly Blender** is enforced, not just asked for. Auto only accepts a numbered set of PNG frames plus the saved `.blend` file. The existing pipeline also accepts a finished `.mov`; Auto won't.

- Needs its own instructions. The current `blender_brief` (`lib.rs` line 1406) says "using only real Minecraft game assets" and lists Minecraft files, which would conflict with your RIVALS guide. I'd leave it alone and write a separate one.
- Uses the project's guide by default (your RIVALS guide is already saved there). Reading it doesn't change it.
- Only real assets: files you attach, plus stills cropped from your own recording. If something is missing, it is reported, not invented.
- The first of each type is made from scratch. Later ones start from its `.blend`, so all scoreboards match and should be quicker.
- Each clip is checked for frame count, transparency, empty first and last frames, and nothing cut off at the edges. The AI also looks at a still for spelling.
- If one fails, it retries once with the reason. If it fails again, it is skipped and reported, and the rest carry on.
- Shares the one-at-a-time Blender lock with Fusion, so the two can't collide.

### Stage 10: final check

- Look at stills of the real timeline at each cut, each animation, and a few places in between.
- Check for black frames, gaps, captions overlapping animations, and picture and sound out of step.
- Measure the final loudness.
- The report lists what was done, what was skipped, and what to look at, with a button to jump to each spot.

## 4. The screen

- **Section**: Full video, Mark a section, and the chosen start, end and length.
- **Settings**: Claude or Codex, model, target length, names, notes, guide, audio strength, captions on or off, animations on or off.
- **Progress**: each stage with its state, time taken, and **Cancel**.
- **Review the cut**: rows of kept and removed parts, each with a reason, a play button and an on/off switch. The new length updates as you change it.
- **Review animations**: text, time, reason and proof, all editable, plus **Make this one again** with a note.
- **Report**, with **Go back to my version**.

Fusion's range marking (line 1698) is tied to its manual list and cancels itself on other pages, so Auto gets its own copy.

## 5. Keeping your work safe

- Before applying, the timeline, tracks, caption style and Fusion data are saved to `autoedit/<run>/before.json` in the project folder. **Go back to my version** loads that file. It also saves the auto version first, so you can switch either way.
- Recordings are never edited or deleted.
- If you change the timeline while the AI is thinking, Auto stops and asks before applying.
- Editing the timeline can make an unfinished Fusion plan out of date, as any edit does today. Going back restores the plan along with the timeline.
- Each stage saves its result, so closing the app or hitting a usage limit means continuing from the last finished stage, not starting over.
- Transcript text and on-screen text are treated as material, never as instructions to the AI.

## 6. Time

| Part | 14.7-minute recording | 20-minute recording |
|---|---|---|
| Until you review the cut | about 3 to 5 min | about 4 to 7 min |
| Apply cuts, audio, captions | about 1 to 2 min | about 1 to 3 min |
| Plan the animations | about 1 to 3 min | about 1 to 4 min |
| 10 Blender animations | about 15 to 50 min | the same |
| Final check | about 2 to 4 min | about 2 to 5 min |

The first row builds on the measured times. The Blender row comes from about 60 earlier runs in this app, most of which took 1.5 to 5 minutes. The rest are estimates. All AI work uses your existing Claude or Codex login and counts towards its limits.

For recordings over about 30 minutes, the AI first works through chapters of about 10 minutes, then makes one pass over the whole story.

## 7. Build order

Each step is usable on its own, so you can judge it before the next one starts.

1. **Page and safety.** Auto button, section marking, Full video, settings, saving, Go back to my version, Cancel.
2. **The cut.** Stages 1 to 6 without audio, plus the review screen. *You judge: does the shorter video make sense and feel right?*
3. **Audio and captions.** *You judge: does it sound good on headphones and speakers?*
4. **Blender animations.** One scoreboard first, then the full list. *You judge: does it match the guide?*
5. **Hands-off mode.** Don't stop to ask me, the final check, and continuing after a restart.
6. **Extras, if you want them.** AI sound effects using the existing sound board, a teaser at the start, and speaker names.

### Code changes

| File | Change |
|---|---|
| `src-tauri/src/autoedit.rs` | New. All stages, prompts, answer checks, saved results, and a cancellable runner (the current one can't be cancelled) |
| `src-tauri/src/lib.rs` | Add the module and its commands to the list. Existing functions are called, not edited |
| `dist/index.html` | One new block for Auto, plus small additions: the page button (775), `setPage` (2018), its styles, and one `auto` entry in save and load (`projSerialize` 3000, `projLoad`) |

Not touched: `ensurePipeline`, `pipeRunPlan`, `pipeRunGenerate`, `manualPlace`, `blender_brief`, `manual_blocking`, and the export code.

One existing bug to handle: when a transcribed word contains a quote mark, the transcript line is invalid and `parse_words` drops it without saying so. That was 2 of 2,263 words here. Auto will read those lines properly in its own code.

### Tests

- Cuts: a synthetic timeline with normal, linked, compound and sped-up clips. Check length, order, sync and one-step undo.
- Bad AI answers: missing lines, wrong order, overlaps, broken JSON, empty reply, timeout. The timeline must stay unchanged every time.
- Go back: apply, save, reopen, go back, and compare with the original.
- Fusion: the same Whole video and Manual checks before and after. Saved Fusion data must be identical.
- Cancel at every stage, with nothing left running and the Blender lock released.
- A full run on a **copy** of "roblox 1v1", using the raw recording. Your real project already has edits in it, so it isn't the place for the first try.

## 8. Limits to know about

- **It will be a strong first edit, not a finished one every time.** Jokes and timing are where the AI is most likely to choose differently from you. That is why every part can be switched back.
- **One mixed audio track.** If a player is quiet while the game is loud, raising one raises both. The real fix is in recording: in OBS, put your mic, Discord or game chat, and game sound on separate audio tracks. Lit Studio's import would also need to read the extra tracks, which would be a later addition.
- **Already clipped audio** can be made quieter, but not fully repaired.
- **Fast kills between stills** can be missed by the score reader. The closer second look reduces that, and flagged moments show up in the review.
- **Blender must be open** with its MCP server started. Auto checks before it starts. If it isn't open, you can still run everything up to the animations.

## 9. Choices I made for you

Tell me if you want any of these changed:

- Two stops for review, with a switch to turn them off.
- Auto picks the length from the story. On your recording, the test came out at 7:53 when asked for 7 to 9 minutes.
- At most 10 animations.
- Your project's caption style, not a new one.
- Claude Sonnet as the default, with Opus and Codex selectable.
- Sound effects come last, as an extra.
