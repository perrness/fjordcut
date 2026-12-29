# Fjordcut for Apple Silicon

[Download the Apple Silicon app](https://github.com/perrness/fjordcut/releases/latest) · [Full manual and shortcuts](Manual-en.md) · [Agent guide](MCP.md#mcp-reference) · [Build locally](Development.md)

For Apple Silicon and macOS 13 or later, choose the file ending in `-macOS-arm64.zip` under **Assets**. Unzip it, move **Fjordcut** to **Applications** and open it there. Quit any older copy before replacing it. No account is required by the editor. Keep a copy of important projects and original media.

The app has a local ad hoc signature and no Apple Developer ID or notarization. If macOS cannot verify the developer, only proceed if you trust the download. After trying to open it, use **System Settings → Privacy & Security → Open Anyway** if offered. If macOS says the app is damaged, stop and get a fresh copy from [GitHub Releases](https://github.com/perrness/fjordcut/releases/latest). See [Apple's guidance](https://support.apple.com/en-us/102445).

**F1** opens the searchable manual. Press **⌘/** for shortcuts. Press **J**, **K** and **L** for silent reverse, stop and forward playback. Mark a range with **I** and **O**. Play with **P** or loop with **⇧P**. **U** auditions local songs. Use **A** for the existing mix, **B** for a trial, **Enter** to apply or **Esc** to cancel.

The following two workflows use the [source build from `main`](Development.md#local-build). The 0.1.5 and 0.1.6 downloads use the [earlier MCP setup](https://github.com/perrness/fjordcut/blob/v0.1.5/docs/MCP.md).

**Live feedback.** Connect your client under **AI assistant → MCP settings** and open the same folder in a new local session. Click **Copy listening prompt** and paste it once into Claude Code or Codex. When you see **MCP listening**, right-click the viewer, type a request and press **⌘Enter**. Check replies under **⇧R**. Stop the request in the client when you finish. This uses text comments and includes open requests. [How listening works](MCP.md#listen-while-you-watch).

**Review later.** Right-click the viewer and press **⌘Enter** to save each comment as you watch. Use **R** for a frame, clip or range. Press **⇧R**, pick a local Codex or Claude Code client and process all open comments together. You can include a small sheet of marked frames. The client starts only when you run the review. **⌘Z** undoes the entire round. **⇧⌘C** copies a reference.

Select **English** on the welcome screen or **EN** in the editor. The app remembers this choice, the panel sizes and the library view. A fresh checkout needs a [local build](Development.md).

For a quick tour, select **Try sample project** and choose a destination folder. **Vestlandet** is a 12-second montage of five original AI-generated stills with music, water sounds, a title and a looping marker. Every copy is independent.

1. Put the footage, music, images and LUTs for your trip inside one folder. Start a **New project** and save the .fjord file there.
2. Drop media from Finder or press **⌘I**. An empty video track fills with the first batch of imported videos. Additional files go into the library. The project name at the top opens the aspect ratio and frame rate controls.
3. Hover across a thumbnail to skim footage. Drag the divider to change the number of columns or switch to list view. Double-click a divider to reset it. Filter by type, search names or titles and sort by name, duration, date added or timeline order. Right-click to change an audio clip between Music and Audio.
4. Drag video from the library onto the timeline. Press **Space** to play or pause, use the arrows for individual frames and press **B** to split. Drag clip edges to trim and the middle to reorder. During a trim the viewer shows the graded source frame. Music, sound effects and graphics keep their own timeline positions.
5. Add music, sound effects, images or a looping GIF at the playhead. Press **⌘T** for a title. Select an overlay and drag in the viewer to move it. The inspector controls its width, opacity, fades and layer order. Audio beyond the last video frame is cut at export.
6. Open **Color** and choose a look. Adjust exposure, contrast, saturation, warmth, tint, shadows, highlights and vignette. Double-click a slider to reset it. Use the half-circle button to compare with the original.
7. For DJI footage select **Camera LUT → +** and choose the correct 3D .cube for the camera and recording profile. Check [DJI's own LUTs](https://www.dji.com/lut). The camera transform is applied before the creative look. The editor does not automatically detect D-Log or D-Log M. Camera-specific LUTs are not included.
8. Press **⌘E** to export as MP4, MOV, MKV, WebM, AVI, GIF or audio only. Choices include 480p, 720p, 1080p, 1440p and 2160p. The project can be landscape, portrait or square. H.264 MP4 is a good sharing default. HEVC Main 10 offers 10-bit output. The project uses Rec.709 SDR. Preview quality is independent of export quality.

In builds from main, choose **⌘E → Mobile 9:16** for Reels, Shorts or TikTok. Scrub the preview and choose **Fill screen** or **Fit**. Use **Adjust in a mobile copy** to edit the 9:16 version separately. Drag in the viewer or use **Clip → Track subject** to follow a person. Click a detail in the original frame, choose **Start tracking**, review the crop and choose **Apply tracking**. Use **Clip → Zoom** if the picture already fits the frame.

For a YouTube upload, choose **MP4 · H.264 · AAC** and **YouTube**. Fjordcut writes a local SDR file at the project frame rate. It never publishes the export. Video export asks macOS to defer automatic system sleep. Keep the lid open for a long render.

## Work on the timeline

Drag a second video to the **Layers** row, hold Option while dropping on the timeline, or right-click in the library and choose **Add as video layer**. Choose **Layer → Fill frame** or **Picture in picture**. Each cutaway has its own source in point, fades, color grade and camera volume. It starts muted. Use **Audio** to bring its sound back in.

- Use ⌘-click for individual items or ⇧-click for a range. **⌘A** selects all, **⇧⌘A** clears the selection. Right-click an item or use the **Edit** menu.
- **⌘C**, **⌘X**, **⌘V** and **⌘D** copy, cut, paste at the playhead and duplicate. Pasting splits a main clip when necessary and inserts copied clips in order. Copied sounds and layers keep their relative times. Other sounds, layers and markers keep their absolute times.
- Copy between projects in the same app session. The Mac clipboard receives a short label. Pasting short plain text on the timeline creates a title. To transfer only the grade, copy a video, select other videos and press **⌥⌘V**.
- **B** splits the selected sound or layer, or the main clip. **Q** and **W** trim the start or end of the main clip. **↑** and **↓** jump between cuts. Use **+**, **−** and **⌘0** to zoom in, zoom out and fit the timeline.
- Press **M** to add a note, move a marker to the playhead or copy times and notes. Click a marker to jump there, double-click to edit. **⇧↑** and **⇧↓** jump between markers.

## Choose a soundtrack

In a build from main, click **Find music** under the library. Search by mood, listen by clicking the waveform and choose **Similar** for alternatives. **Download** stores an MP3 in the Free To Use folder next to your project. Keep that folder with the film. Choose **Try in film**, compare with **A** and **B**, then press **Enter** to keep the song or **Esc** to cancel.

You can also [ask the agent](MCP.md#find-music-for-a-movie) to choose music based on the footage, use several songs for a longer edit and cut to their beats. Enable Free To Use before **Share movie** in Claude Desktop. Music search and downloads need an internet connection. Editing and export work offline.

For personal, non-commercial social posts, choose **Copy credits** when exporting. Paste the link, titles and artists in the post description to comply with the [free license](https://freetouse.com/license). The credits stay out of the picture.

## Fine-tune a grade

The camera LUT runs first. **Basic** sets the look and sliders. **Wheels** gives separate color balance and level for Lift, Gamma, Gain and Offset. Drag inside the circle to tint that tonal region, below the wheel to change the level, or double-click to reset. Under **Curves** edit the master RGB curve and the red, green and blue channels. Click to add a point, drag it to adjust and right-click an interior point to remove it.

**Presets** saves the full grade in the project, including the camera LUT. Applying one copies its editable values. You can also supply shadow, midtone and highlight colors in hex and apply them to the wheels. **G** toggles a waveform, RGB parade or histogram alongside the vectorscope. The scopes measure a small sample of the composited SDR preview, including titles.

![Fjordcut color workspace](grading.png)

## Saving and media

Use **⌘Z** to undo and **⇧⌘Z** to redo. The editor autosaves, and **⌘S** saves immediately. Reopening the same revision restores your playhead, selected item, zoom and scroll position on this Mac for up to eight recent projects. **⇧⌘S** saves a copy that refers to the same original media. Keep source files in place. A .fjord file contains absolute file paths, editing decisions and up to 40 history steps. It does not contain the videos. The project and any single source must fit within 24 hours. Storage is limited to 32 MiB per project file, with older history dropped as needed.

Use the clock button or **⌥⌘S** to name a working version before a big change. Restoring a version is one undo step. Back up the original media, project and adjacent .fjord.history folder together.

If files moved, click the project name and choose **Find missing files in a folder**, then check the matches. Right-click in the library to reconnect a renamed file. Fjordcut checks media properties, plus size and short samples for new imports. Always verify important footage.

Some sources require an initial, full-size conversion under ~/Library/Caches/Fjordcut. A supported file extension cannot guarantee a decodable stream. Encrypted files and some camera-specific formats may fail. When an original is in a protected folder, [macOS may request access](https://developer.apple.com/documentation/bundleresources/information-property-list/nsdocumentsfolderusagedescription). Check for a system prompt if loading pauses.

## Use an assistant

Open **AI assistant** in a [build from main](Development.md#local-build).

- **Claude Desktop** — Click **Install** and approve the Fjordcut extension in Claude. If no prompt appears, follow the steps in the panel or click **Show help**. Once installed, **Manage** opens Claude’s Extensions page. Click **Share movie** in Fjordcut, close the panel and ask Claude to edit your movie. Sharing ends when you stop it, close the movie or switch projects. Import and export in Fjordcut.
- **ChatGPT** — Click **Show setup** for instructions. Connect Codex to the project folder and open that same folder in a new local Codex chat in the ChatGPT desktop app. This gives Codex access to the whole folder.

For Codex or Claude Code, select **MCP settings**, choose the folder containing your project and media, then click **Connect** beside Codex or Claude Code. Open the same folder in a new local session and approve access when prompted. Choose duration, pacing and a color style in the app and use **Copy edit brief**. Edit the request before sending it to your client.

> Cut these four hours down to a twenty-minute YouTube travel vlog. Hook the audience with the summit, rewind to the ferry and end quietly by the water. Keep the shadows cool, the highlights warm and skin tones natural. Show me a contact sheet before export.

The agent can search approximate local subject labels and choose shots by number. It can inspect selected highlights, adjust palettes, apply a whole chapter plan with its draft ID and verify the result from the rendered timeline. Check the story and sound yourself, especially dialogue near a cut.

Named chapters become markers unless a note already exists at that time. The editor picks up saved changes. Each batch can be undone individually. The client can send frame thumbnails, text and file names to its provider. Choose a narrow folder and review your client's sharing settings.

[Connection settings and tools](MCP.md) · [Build and test](Development.md)
