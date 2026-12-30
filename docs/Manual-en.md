# Fjordcut manual

## Getting started

Try a short edit before tackling a long trip. Choose Try sample project on the start screen and pick a folder. Vestlandet is an editable movie with five shots, a title, a GIF, music and the sound of a waterfall.

### Start your own project

Keep footage, music and graphics for a trip in one folder. Press ⌘N to start a project and save the .fjord file there. This makes it easy to give your agent access to just that trip.

Drop two videos from Finder. The first batch of videos fills an empty main track. Click the project name at the top to choose the aspect ratio and frame rate. Matching your camera's frame rate is a good starting point.

### Make the first cut

Press Space to play. Pause just before the action starts. Press Q to trim away the beginning of the clip. Press P to watch that clip again. Use ⌘Z if it starts too abruptly.

Press ⌘E to make a movie. Try 1080p H.264 in an MP4 file for sharing. F1 opens this guide. The keyboard icon takes you straight to the shortcuts.

### Update Fjordcut

Click Update available at the top right. Fjordcut downloads the update and checks its signature. You can cancel the download or close the dialog and keep editing. Click the progress indicator at the top to reopen the dialog.

When you see Ready to restart, choose Install and restart. Fjordcut saves your project and reopens it after restarting. Wait for any import or export to finish first. You can also keep working and let the update install when you quit. macOS may ask for permission to replace the app.

From version 0.1.4 or earlier, install the new app manually once. Quit Fjordcut, unzip the download from GitHub and replace the app in Applications. Your projects are stored separately.

Fjordcut checks GitHub for updates at startup and every 12 hours while the app is open. If a check fails, the app tries again after one hour. It sends no project data.

Choose Fjordcut → Check for Updates… to check manually, read the release notes or turn off automatic checks.

## Library

Use ⌘I to import more files. Pick a category below the search field. Use ⌘F to find names or words in titles. Sort by name, duration, import order or first appearance in the movie. The arrow reverses the order. Sorting keeps your edit intact.

### Find a shot

Drag the divider to give thumbnails more room. The grid adjusts its columns to fit. Double-click the divider to reset its position. You can also switch to a list.

Move the pointer over a video to skim it. Click an item already used in the edit to jump to its first appearance. Double-click or press the plus button to add it again.

### Files that need conversion

Fjordcut first tries to open a file directly. If necessary, FFmpeg can make a local working copy. This takes time and disk space. The original stays in place. Some codecs, protected media and specialist camera formats may need separate conversion.

## Editing

The continuous main video track determines the length of the movie. Drag the center of a clip to change its position. Drag either edge to trim. Other main clips move to close the gap. Sounds, layers and markers stay at their own times.

### Find the right frame

Press J or L to shuttle backward or forward. Repeat for 2× and 4× speed. Reverse skims through frames silently. K stops. Use the left and right arrows to step through frames. Add Shift to move ten frames at a time.

Mark in and out with I and O. Play the range with P or loop with ⇧P. Without a range, P plays the main clip under the playhead. Clear the range with ⌥X.

### Choose a format and frame a shot

Click the aspect ratio above the viewer. Choose 16:9, 9:16 or 1:1 for the whole project. Each clip keeps its settings. To keep the wide movie and edit a separate 9:16 version, choose Create mobile copy. Save it in the same folder. The copy opens with clips filling the phone screen. Videos on locked layers keep their width as a percentage of the frame.

Move the playhead to the shot you want to change. Choose Fill and drag the picture in the viewer. If the person is on the left of the recording, drag the picture to the right. Use Zoom under Clip to move closer. The crosshair button centers the picture. Fit shows the whole image at 1× zoom and may leave black bars. If you select an item on a visible, unlocked layer, dragging moves that item. Select the main clip to move the video again.

Manual framing stays fixed throughout a clip. Press ⌘Z to undo a drag.

### Follow a moving person

Select a main video clip and open Clip → Track subject. Scrub until you can see the person clearly. The window shows the entire original frame, so you can select someone outside the mobile crop. Click a distinctive detail that moves with the person, such as a jacket pocket. The outline shows how much of the picture will be visible.

Choose Start tracking. Fjordcut follows colors and details forward and backward from your chosen frame. Analysis runs locally. Scrub to review the result, especially when someone crosses the shot or the subject disappears. If tracking is uncertain, the preview opens at the first missed sample. The crop moves smoothly across short gaps between matches and holds its position during longer losses. Tracking does not recognize individuals and can follow the wrong subject. Choose Pick again to try another point or Cancel to keep the original edit. If another editor changes the project or the recording is replaced, the draft closes. Select the subject again in the updated clip.

Choose Apply tracking to save the movement in the project. The clip stays in one piece with the same audio, speed and duration. Tracking uses Fill, keeps your zoom and resets manual offsets. Framing can only move where the picture extends past the canvas. Increase Zoom or switch to 9:16 if needed. Drag in the viewer to offset the whole movement. Stop or Fit restores fixed framing. Press ⌘Z to undo a change. Applying the same track with no change to framing leaves the undo history unchanged.

### Split and assemble

Press B to split the selected sound or layer item at the playhead. If you select an entire layer, you can split the one item under the playhead. Select a single item when several overlap. Select the main track to split the main video. Q keeps the part of the main clip after the playhead. W keeps the part before it. Use S to snap sounds and layers to nearby cuts.

⌘-click to select individual items or ⇧-click a range. Press ⌘C or ⌘X followed by ⌘V. Video is inserted at the playhead. Selected sounds and layers keep their relative timing. You can copy between projects in the same session.

### Change speed

Select a video clip and open Clip. Drag Speed from 0.25× to 4×. Camera sound follows the clip. Music and sound effects keep their timeline positions. Double-click the slider to return to 1×.

Export uses a temporary uncompressed audio file for retimed camera sound. Allow about 12 MB per minute of retimed material. Playback and export use different methods to preserve pitch. Listen to the result after large speed changes.

### Markers

M opens markers and notes. Type a short chapter name and press Enter. Click a marker to jump or double-click to edit it. Copy times and notes to make a chapter list.

## Layers and titles

Click + Layer next to Timeline to add an empty layer on top. Drag videos, images or GIFs from the library onto the layer. You can also drag a timeline item up or down to another layer.

Click a gap on a visible, unlocked layer to set the playhead. Click Text, paste a copied overlay with ⌘V or double-click a visible title in the library. The new item appears where you clicked. Press ⇧⌘A to clear the selection, even on an empty layer.

Drag the dots or the name on the left to move the entire layer. The top layer appears in front. Hold a layer or clip near the top or bottom edge of the tracks to scroll while dragging. Click the name to select the contents or double-click to rename the layer. Overlapping items on the same layer appear on separate lines.

Click the eye to hide both picture and sound in the preview and the exported movie. When you copy or duplicate hidden items on the timeline, the copies go on a new hidden layer. Click the padlock to protect a layer from changes. You can still select and copy items from locked layers, even together with items from other layers. Click the padlock again to unlock it.

Click the layer name and press Delete to clear an unlocked layer. The empty row stays selected so you can add new items there.

To remove the entire layer, open the three-dot menu or right-click the name and choose Delete layer… Fjordcut asks for confirmation if the layer contains items. Imported media stays in the library. Titles on the layer disappear from the text list. Press ⌘Z to restore the layer and all its contents.

### Titles

Press ⌘T to create a title or paste short plain text from your Mac onto the timeline. Adjust text, style and duration in the inspector. Drag in the viewer to position an item. When the entire layer is selected, the inspector follows the item you just moved. If several items overlap, select one first.

The library copy button keeps hidden titles hidden. If you drag a title onto a specific layer, the copy uses that layer's visibility.

### Generate subtitles from speech

Choose Timeline → Generate Subtitles… once your cut is ready. To subtitle just one conversation, mark its start with I and its end with O first. Choose the spoken language and click Transcribe. The bundled Whisper Turbo model recognizes speech on your Mac without a network connection or account.

Fjordcut uses audible camera sound, video layers and sound clips. It skips tracks marked as music by default. If a long interview is in a separate audio file, include music tracks or change its category to Audio in the library.

Review the draft and add the subtitles. Click a text layer to correct names or dialect words. Drag its edges to adjust timing. Subtitles stay at their timeline positions and are rendered into the exported picture. Check their timing after recutting video. ⌘Z undoes the entire insertion.

You can also ask a connected agent to “add subtitles to the conversations.” It can apply the result without fetching the text. If you ask it to read the transcript, your client may send the text to its provider.

### Images and animations

Drag a PNG or GIF from the library to the timeline. Select the layer and adjust its size, opacity and fades. A GIF loops for as long as the layer is visible. Start with a video to give the movie a duration.

### Picture in picture

Drop video on a layer or hold ⌥ as you drop. Fill the frame or place a smaller shot on top of the main picture. Grade it independently. Video layers start muted. Raise the volume in Audio to hear them.

To let interview audio continue over a detail shot, put the detail on a layer and keep the interview on the main track.

## Audio and music

Import music and sounds that you have permission to use. Audio files of at least one minute start in Music. Right-click a card to change its category throughout the project.

### Find free music

Choose Find music at the bottom of the library or Timeline → Find Music. Browse free songs from Free To Use, choose a mood or search for a term such as “ambient”. Scroll for more results. Click a song to play or pause. Click the waveform to jump to another part. Choose Similar to find songs in the same style.

Listening leaves the project unchanged. Choose Download to save an MP3 in the Free To Use folder beside your .fjord file and add it to Music. If you have video on the timeline, choose Try in film and press Enter to keep your choice. Undoing the import leaves the file available for Redo.

Search terms and track IDs go to Free To Use. Your footage stays off the music service. Browsing and downloading need an internet connection. You can edit and export downloaded music offline. Keep the music folder with the project when you move it.

If Fjordcut reports that a song changed, choose Locate originals and select the folder with the original MP3. If you renamed the file, right-click the track in the library and choose Relink original.

The free license covers personal, non-commercial social posts with credit in the description. See Terms in the music browser. Right-click a downloaded track in your library to copy its credit.

### Compare two mixes

Place the playhead where the music should begin. You can also mark the boundaries of a new song with I and O. Press U and pick an audio file. Song in sets the starting point within the music. Adjust volume in the same panel.

A plays the existing mix. B plays the proposed mix for up to twelve seconds. Choose whether to replace a music item at the playhead or add a new song. Replacing music keeps the original start and fits the fades to the available length.

Enter applies your choice. Esc cancels. You can undo the change with ⌘Z. The end of the main video track sets the end of the exported audio.

### Keep voices and ambience

Right-click a video in the library to add just its sound. Select an audio item on the timeline, adjust volume and add short fades. Loop the transition with ⇧P. Use B to split an audio item and mix each part separately.

## Color grading

Select a video clip or video layer and press 1. When you select a whole layer with several items, the inspector shows the item at the playhead. If items overlap, click the video you want to adjust. Press V to compare the grade with the original colors. This only changes the viewer.

### DJI D-Log and D-Log M

Use the plus button next to Camera LUT and choose a 3D .cube for the exact camera and recording profile. Check whether the footage is D-Log or D-Log M. Start with a technical conversion to Rec.709. Skip this conversion on shots already in the target color space.

If you remove the video while a LUT is importing, the LUT still appears in the library. Select a video clip, right-click the LUT and choose Apply to selected video.

### Balance the picture

Start neutral. Press G to watch the waveform, RGB parade and vectorscope while adjusting exposure, warmth and tint. Scopes sample a scaled SDR preview that can include titles and layers.

In Wheels, Lift affects darker areas, Gamma midtones, Gain highlights and Offset the whole image. Drag inside a wheel to change color and below it to adjust level. In Curves, click to add points, drag to move them and right-click an interior point to remove it.

### Create a look

Start with a preset or a palette. Subtle teal shadows and warm highlights can tie together travel shots from changing weather. Fine-tune each clip. Double-click a slider to reset it.

Save the settings as a project preset. ⌘C followed by ⌥⌘V also copies the camera LUT. Check the profiles before using the same grade across cameras. The project is Rec.709 SDR, including 10-bit exports.

## AI assistant and feedback

Click AI assistant. For Claude Desktop, keep media in the same folder as the open .fjord file or its subfolders. Your client may share text, file names, images and audio clips with the AI service.

### Claude Desktop

Click Install and approve Fjordcut in Claude Desktop. If no prompt appears, follow the steps in the panel or click Show help. In Claude, go to Settings → Desktop app and click Manage next to Extensions. Click Show Fjordcut.mcpb in Fjordcut and drag the file onto Extensions in Claude.

On Windows, open Claude from the Start menu. You don't need to locate Claude.exe. If you prefer to use the file picker, choose Copy file path in Fjordcut. Under Extensions in Claude, choose Advanced settings → Install Extension. Paste the path into File name and approve the installation.

Installed means Fjordcut found the extension in Claude. Click Manage and choose Configure next to Fjordcut in Claude. Check Local MCP servers to see whether the server is running.

If you see Update extension after moving Fjordcut or getting a newer version, click it and approve the replacement in Claude. If Fjordcut shows Installed without an update link but is missing from Claude's list, choose Manage → Create new installation file in Fjordcut.

Choose Share movie in Fjordcut. Close the panel and ask Claude “Can you make a 45-second rough cut of the movie I’m sharing from Fjordcut?” The extension can read and edit the shared movie using its library. Import and export in Fjordcut. Choose Stop sharing when you’re done. Closing or switching movies also stops sharing. If another app replaces or overwrites the movie file, reopen it and share it again.

For Claude to find and download music, check Allow music search and downloads from Free To Use before you choose Share movie. This setting applies to this share only. Stop sharing also cancels Claude’s active music searches and downloads.

### ChatGPT

Click Show setup and then Connect next to Codex. Select Codex in the ChatGPT desktop app and open the same project folder in a new local session. Approve Fjordcut and paste the prompt from your movie. Only use a folder you trust. Codex gets access to the whole folder.

### Codex and Claude Code

Click MCP settings and choose a dedicated folder containing your project and media. Click Connect next to Codex or Claude Code. Open that same folder in a new local session and approve it and the server if prompted.

Configured means the settings are saved in the folder. Active session means the client started the server. Disconnect removes Fjordcut from future sessions. Close running sessions separately. The setup files contain local paths. Check them before sharing a folder.

Use a client you trust. It can send text, file names, frames and audio clips to the model provider. Its account terms and usage limits apply.

### Fjordcut skill

Fjordcut skill is an optional guide to storytelling, editing, color grading, music and sound mixing. Click More info in AI assistant to see how to use it.

Open a movie or choose a project folder. Check Codex or Claude Code next to Fjordcut skill. Review the full path and click Install for your client. The files go in .agents/skills/fjordcut for Codex or .claude/skills/fjordcut for Claude Code inside the project folder. You can copy the path and choose Show in folder after installation. Fjordcut preserves custom changes.

Connect in MCP settings to give your agent access to the movie. Open the same folder in a new local session and type $fjordcut in Codex or /fjordcut in Claude Code followed by your request. Disconnect leaves the guide in place.

### Request a rough cut

Choose duration, pacing and colors and copy the editing brief to your client. Describe the trip, essential scenes and atmosphere. Ask for a named version before major changes and a contact sheet before export.

Choose 9:16 · Reels, Shorts, TikTok for a short mobile edit. Try “Make a 30-second Reel. Start with the jump, keep the skier in view and show me the crops before export.” Your agent can choose shots, follow a moving subject and review the portrait movie. For example, ask it to follow the skier in the red jacket throughout the shot and check the beginning, middle and end. With Claude Desktop you can create a mobile copy in the viewer and share it before starting.

If you have yet to choose music, ask the agent to find it in the editing brief. Try “Find atmospheric music that fits the mountain hike. Start gently, use more songs as needed and cut to the beat. Lower the music under speech.” The agent can look at selected frames, search for suitable songs, download them and place them in order.

If you already chose the music, put the songs on the timeline and mark them as Music before copying the brief. The agent can follow the beats in the part you selected from each song. If songs overlap, indicate which should set the pace.

Your agent can inspect local samples, choose chapters and build an editable movie. Sampling can miss brief moments or important words. Review the story, dialogue and rhythm yourself.

### Point at the picture

Right-click a spot in the viewer and write “let this play a little longer”. Use R for a frame or an entire clip. Set I and O before R to comment on a range. ⌘Enter saves the request to the project. Click the layer name before pointing to attach the comment to the item at the playhead. If items overlap on that layer, select the one you want to comment on first.

### Listen while you watch

After connecting, click Copy listening prompt in MCP settings or under ⇧R. Paste it once into Claude Code or Codex in the same project folder. The prompt asks your agent to pick up open requests as well as new ones. Fjordcut sends typed comments and needs no microphone access.

MCP listening or Sharing · listening means your agent is waiting for a comment on this film. Right-click the picture, type “a bit more color here” and press ⌘Enter. Keep watching. Use ⇧R to see the change described in the thread or follow up with “a little less”.

The indicator can disappear while your agent works or waits for permission. If it stays off, check the client. Your comments are saved even if the session stops. Stop the request in your client before switching to a group review. Closing the panel leaves the session running.

### Process comments together

Save comments while watching. The speech bubble counts open threads. Press ⇧R, choose Codex or Claude Code and click Process comments. Your signed-in local client starts for this round. It needs no listening session or separate server. The button shows how many open threads it will process.

The client receives text, timing and settings for the marked items. Include a contact sheet to share small stills with pins for this round. The button handles trims, color, framing, levels, fades, titles and overlays. A pin identifies the subject. Grading affects entire shots. In a range, ask for “a little more color” to raise saturation from each shot’s own level or “set saturation to 1.2” for a shared value. Ask your connected MCP client for more complex changes.

To lower music under a video, select the music track before commenting. At a cut within one recording, a shot needs room to extend without repeating footage. Sound and layers can extend only as far as the end of the main track.

Wait until the round finishes before editing. Replies and changes are saved together. Choose Undo review or press ⌘Z in the thread list. Press ⇧⌘Z to redo the review. If you cancel, the client fails or the project changes, no partial result is saved. Reopening an answered thread shows the previous reply. Write a new message to include it in the next round.

If two comments ask for the same adjustment, Fjordcut applies it once per item. If the client proposes different values for one setting on the same clip, combine your requests in a single thread, mark the other one Done and try again.

A point follows the same source frame as the clip moves. Removing the frame detaches the thread. ⇧⌘C copies the filename and time if you want to send a reference manually.

If another editor splits, removes or replaces an item on a layer while you’re writing, Fjordcut keeps your draft. You can still reply to an existing thread even if the layer is gone. If the thread itself is gone or a new comment has lost its frame, select the clip you want on the timeline and press R to continue. You can also choose Discard draft.

## Project files

You can open older .fjord files with their undo history. After the first save, the project requires a version of Fjordcut that supports the new layers. Keep a copy before editing if you still need to use an older version.

Fjordcut autosaves. Press ⌘S to save immediately. A project remembers up to 40 undo and redo steps. Older steps are dropped as the file approaches 32 MiB. A source or timeline can be up to 24 hours long.

### Before trying another cut

Press ⌥⌘S and name a version. When you restore a version, you can undo with ⌘Z. Press ⇧⌘S to keep working in a separate copy.

### Back up your edit

A .fjord file contains edits and file paths. Also copy the originals, LUTs and the folder ending in .fjord.history. Reopening the same revision on this Mac lets you resume at the last playhead position.

If files have moved, click the project name and find missing files. Check the matches before accepting. Right-click a single file in the library to reconnect it.

## Export

Press ⌘E. Check the format, dimensions and frame rate. Pick an unused filename with the correct extension. Export uses a snapshot from the moment you start, so you can continue editing while it runs.

If you used songs from Free To Use, choose Copy credits in the export window. Paste the titles, artists and link in the description when posting to YouTube, Instagram or another social platform. The reminder appears in Fjordcut and stays out of the picture. Library-only tracks, tracks at zero volume and audio after the last frame are excluded.

### Instagram Reels, YouTube Shorts and TikTok

Choose Mobile 9:16 in the export window to save a local 1080 × 1920 MP4 file with H.264 video and AAC audio when present. The movie keeps its duration and frame rate. Drag the slider below the preview to check several moments.

For a wide or square movie, choose Fill screen or Fit. Export leaves the project unchanged. Choose Adjust in a mobile copy to reframe individual shots and check titles and layers. An existing 9:16 movie keeps the framing from the viewer. Choose Project in the export window to set the resolution and file format yourself.

### Where will people watch?

For YouTube, choose H.264 in MP4 with YouTube quality. This produces a local file. 1080p is Full HD and 2160p is 4K UHD. Portrait swaps width and height. Square uses the shorter side.

HEVC Main 10 gives you 10-bit video. ProRes 422 and HQ in MOV are useful for further editing and need more storage. AV1 and VP9 can take a while. You can also export a silent GIF or just the audio mix.

### Check the result

Light, normal and sharp preview settings only affect the player. Watch your exported movie at full size. Check the first and last seconds, the transitions and the places where music and speech overlap.

## Shortcuts

⌘ means Command, ⌥ means Option and ⇧ means Shift. Click the timeline when you finish typing in a text field.

### Project and library

| Key | Action |
| --- | --- |
| ⌘N / ⌘O | New project or open a saved project |
| ⌘I | Import files |
| ⌘F | Search the library or manual |
| ⌘S / ⇧⌘S | Save or save a copy |
| ⌥⌘S | Save and restore project versions |
| ⌘E | Export the movie or just the audio |
| F1 / ⌘/ | Manual or shortcuts |

### Playback

| Key | Action |
| --- | --- |
| Space | Play or pause |
| J / K / L | Reverse, stop, forward. Repeat J or L for 2× and 4× |
| ← / → | One frame back or forward |
| , / . | One frame back or forward |
| ⇧← / ⇧→ | Jump ten frames |
| ↑ / ↓ | Previous or next edit |
| ⌘← / ⌘→ | Start or end of movie |
| I / O / ⌥X | Mark in, mark out, clear range |
| P / ⇧P | Play or loop a selection |
| M | Markers and notes |
| ⇧↑ / ⇧↓ | Previous or next marker |

### Editing

| Key | Action |
| --- | --- |
| B / ⌘B | Split at playhead |
| Q / W | Trim start or end to playhead |
| S | Toggle snapping to clip edges |
| ⌘-click | Toggle individual items in the selection |
| ⇧-click | Extend the selection |
| ⌘A / ⇧⌘A | Select all unlocked timeline items or clear the selection |
| ⌘C / ⌘X / ⌘V | Copy, cut or paste |
| ⌘D | Duplicate selection |
| ⌥⌘V | Paste grade and camera LUT |
| ⌘T | Add a title at the playhead |
| Delete | Remove selected timeline items |
| ⌘Z / ⇧⌘Z | Undo or redo |
| + / − / ⌘0 | Zoom in, out or fit timeline |

### Viewer and color

| Key | Action |
| --- | --- |
| F / Esc | Expand the viewer or go back |
| 1 / 2 / 3 | Open color, clip or audio tools |
| ⇧1 / ⇧2 | Open looks or color wheels |
| ⇧3 / ⇧4 | Open curves or presets |
| G | Toggle video scopes and library |
| V | Compare with original colors |

### Audition music

| Key | Action |
| --- | --- |
| U | Open or close the audition panel |
| A / B | Play current or proposed mix in the panel |
| Enter / Esc | Apply music or cancel audition |

### Feedback

| Key | Action |
| --- | --- |
| R / ⇧R | Leave feedback or show threads |
| Right-click | Pin a comment in the viewer |
| ⌘Enter | Send or save a comment |
| ⇧⌘C | Copy clip reference and time |
