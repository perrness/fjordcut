# Fjordcut

A local video editor for Windows x64 and Apple Silicon Macs. Cut a trip by hand, ask Codex or Claude Code for a rough cut, or switch between the two in the same project.

**[Download Fjordcut 0.1.6 for Windows x64](https://github.com/perrness/fjordcut/releases/download/v0.1.6/Fjordcut-0.1.6-Windows-x64.zip)** · **[Mac (Apple Silicon)](https://github.com/perrness/fjordcut/releases/download/v0.1.6/Fjordcut-0.1.6-macOS-arm64.zip)** · [Release notes](https://github.com/perrness/fjordcut/releases/tag/v0.1.6) · [Manual](docs/Manual-en.md) · [Shortcuts](docs/Manual-en.md#shortcuts) · [Norwegian manual](docs/Manual-no.md)

![Fjordcut showing the library, a travel film in the viewer, color adjustments and a five-track timeline](docs/editor.png)

## Install and open

### Windows

Choose **Extract All** on the ZIP, open the extracted **Fjordcut** folder and run **Fjordcut.exe**. Keep the other files and folders beside it. Windows may show an unknown publisher warning on first launch. If you have 0.1.5, extract the new ZIP to a fresh writable folder once. From 0.1.6, click **Update available** to download and verify a signed update inside Fjordcut. Choose **Install and restart** to save and reopen your project or keep working and install on quit. Use **Menu → Check for Updates…** for a manual check. See [Windows setup, shortcuts, project transfer and build instructions](docs/Windows.md).

### Mac

You need **Apple Silicon and macOS 13 or later**. Download just the app ZIP above (about 570 MB). It includes Whisper Turbo for offline subtitles.

1. Double-click the ZIP if your browser has not already unpacked it.
2. Drag **Fjordcut** to **Applications**. If you have a previous copy, quit it first and replace the app. Your projects are separate.
3. Open **Fjordcut** from Applications. Choose **Try sample project** and a folder to get an editable 12-second film with five shots, a title, music, a sound effect and a looping GIF.

**Fjordcut is the only app you need to start.** It runs the included FFmpeg and Whisper Turbo automatically when needed. Editing, subtitling, grading and exporting work offline without a terminal, server, account or subscription. Connecting your own AI client is optional.

### Get updates on Mac

**On 0.1.4 or earlier?** Follow the installation steps above once to get the built-in updater.

From 0.1.5, click **Update available** at the top right to download and verify the signed update inside Fjordcut. You can close the dialog and keep editing. Choose **Install and restart** to save and reopen your project, or let the ready update install when you quit. macOS may ask for permission to replace the app.

Fjordcut checks GitHub at startup and every 12 hours while open. Use **Fjordcut → Check for Updates…** to check manually, read the release notes or turn off automatic checks. The check sends no project data.

### If macOS blocks the first launch

This build uses a local ad hoc signature. It has no Apple Developer ID or notarization. If macOS cannot verify the developer, first make sure you trust the download. After trying to open it, go to **System Settings → Privacy & Security → Open Anyway** if available. A managed Mac may restrict this option. See [Apple’s instructions](https://support.apple.com/en-us/102445).

If you downloaded 0.1.0 or 0.1.1 and saw a **damaged** alert, replace the old app with 0.1.6. Those builds lacked a signature covering the full bundle. If macOS reports that a current download is damaged, stop and get a fresh copy from [GitHub Releases](https://github.com/perrness/fjordcut/releases/latest). Keep system protections enabled.

## Make your first cut

1. Put footage, music, graphics and any camera LUTs for a trip in one folder. Create a **New project** and save the `.fjord` file there. Select the project name at the top to set the frame rate and aspect ratio.
2. Drag videos from Finder or press **⌘I**. The first import fills an empty video track. Later imports go into the library. Hover over a thumbnail to skim it, then drag it onto the timeline.
3. Press **Space** to play. Use the arrow keys for precise positioning and **B** to split. Drag an edge to trim or the middle to reorder. **Q** removes the beginning of the main clip up to the playhead, and **W** removes the rest after it.
4. Add music and sound effects at the playhead. Press **⌘T** for a title. Drop an image or animated GIF onto the timeline and drag it in the viewer to position it.
5. Press **⌘E** to export. For a first film try **MP4**, **H.264** and **1080p**. The main track sets the length. You can keep editing while a fixed version renders.

**F1** opens the searchable offline handbook. **⌘/** shows the shortcuts. Select English on the welcome screen or use **EN** in the editor. The app remembers your language, panel widths and library view.

### Find and arrange media

Drag the library divider to change the number of columns, double-click to reset it or switch to a list. Filter by video, music, audio, text, graphics or LUT. Search names and titles, then sort by name, duration, date added or first use in the film. Sorting leaves your timeline in place. Right-click audio to change its category.

- Select individual items with ⌘-click or a range with ⇧-click. Use **⌘C**, **⌘X**, **⌘V** and **⌘D** to copy, cut, paste and duplicate. You can copy between projects in the same session.
- Pasting video inserts it at the playhead and splits the current shot when needed. Sounds, layers and markers keep their timeline positions. A pasted group of sounds or layers keeps its internal spacing.
- Press **M** to add a marker or note. Click a marker to jump to it and double-click to edit it. You can copy the times and notes as a chapter list.
- Drag video onto **Layers** for a cutaway or a picture in picture. Adjust crop, size, opacity, fades, layer order and grade independently. Video layers start muted. Use **Audio** to bring their sound back.

### Subtitle a conversation

Choose **Timeline → Generate Subtitles…**, select the spoken language and review the draft. Mark a range with **I** and **O** first to subtitle just that part. Recognition runs offline on your computer. The app includes the model and needs no API key or separate installation.

You can also ask a [connected agent](docs/MCP.md#tekst-samtalene) to “Add subtitles to the Norwegian conversations in Reise.fjord.” Correct any names on the timeline before exporting. The text becomes part of the picture. **⌘Z** undoes the whole insertion.

### Compare music with the picture

Press **U** to audition a local track. Choose where the song should start and set its volume. **A** plays the current mix and **B** previews the proposed change. Press **Enter** to apply or **Esc** to cancel. Import audio you have permission to use. The YouTube export preset saves a local file and does not connect to a music catalog.

## Color grading and DJI footage

![Color wheels for Lift, Gamma, Gain and Offset alongside the waveform and vectorscope](docs/grading.png)

For D-Log or D-Log M, choose **Color → Camera LUT → +** and import a 3D `.cube` matching the camera and recording profile. Check [DJI’s LUT library](https://www.dji.com/lut) or [Osmo Pocket 3 downloads](https://www.dji.com/osmo-pocket-3/downloads). Camera LUTs are supplied by the user. Apply the technical conversion only to clips recorded with that profile.

- **Basic** applies the camera transform first. Choose a starting look, then adjust exposure, contrast, saturation, warmth, tint, shadows, highlights and vignette. Double-click a slider to reset it. Use **V** to compare against the original.
- **Wheels** adjusts Lift, Gamma, Gain and Offset. Drag inside a wheel to change its color balance and below it to adjust the level. A three-color palette can set the shadows, midtones and highlights.
- **Curves** provides a master RGB curve and individual red, green and blue curves. Add a point with a click, drag to adjust and right-click an interior point to remove it.
- **Presets** saves editable grades in the project, including the camera LUT. Copy a clip and use **⌥⌘V** to paste just its grade onto selected clips.
- **G** shows the waveform, RGB parade or histogram alongside the vectorscope. These scopes sample the composited preview, including titles. Use them as a guide.

The project uses Rec.709 SDR. HEVC Main 10 offers 10-bit output. HDR mastering and automatic detection of log profiles are outside this version. Supported LUTs have 2 to 65 points per axis and a normalized 0–1 domain.

## Edit with Codex or Claude Code

Fjordcut includes a local [MCP server](docs/MCP.md#mcp-reference). For optional agent editing, open **MCP**, select the trip folder and copy the setup command for your client. Review and run it once in Terminal, then start a new client session. The client launches the server on demand over standard input and output. There is no separate server to run by hand.

Choose a target duration, pace and look. Use **Copy edit brief** or try a request like this.

> Cut these four hours into a 20-minute travel vlog for YouTube. Open with eight seconds at the summit, rewind to the ferry and end quietly by the water. Keep the shadows cool, the highlights warm and skin tones natural. Save a version before replacing any shots. Show me a contact sheet before exporting.

Fjordcut scans samples locally. An agent can inspect selected moments, plan chapters, preview a storyboard and apply the plan by ID. This keeps most frame data and edit lists out of the conversation. Sampling can miss an important moment, and subject labels can be wrong. Review the pacing, dialogue and music before exporting.

### Leave feedback on a frame

![An English feedback panel with a pin on a frame, the source time and a request to extend the shot](docs/feedback.png)

Right-click in the viewer, type **“Hold this shot a little longer”** and press **⌘Enter**. Use **I** and **O** before **R** for a range. **⇧R** opens the threads.

Ask your active agent to check `get_feedback` while you review the cut. It can wait up to 45 seconds per call, read the pin and source timing, adjust the clip and reply in one undoable step. If the agent is offline, comments stay in the project. A pin identifies a location. Color changes apply to the selected clip or layer.

Use a dedicated folder for each project. Your client may share text, file names, frames and audio excerpts with its provider. Its privacy settings, account requirements and fees apply. See the [agent guide](docs/MCP.md#mcp-reference).

## Save, undo and reconnect

Fjordcut autosaves. **⌘S** saves immediately. **⌘Z** and **⇧⌘Z** undo and redo across sessions. Use **⌥⌘S** to save a named version before a large change. Restoring one is a single undo step. **⇧⌘S** saves a copy.

Back up the original media, the `.fjord` file and the adjacent `.fjord.history` folder together. Projects reference original files by path. They keep up to 40 history steps within a 32 MiB file limit. A source or timeline can be up to 24 hours long.

Click the project name and choose **Find missing files in a folder** to reconnect moved footage. Right-click a library item to reconnect a renamed file. Check the matches before accepting them.

## Formats

On Windows, Fjordcut uses bundled FFmpeg and FFprobe executables. On Mac, Fjordcut uses the macOS media frameworks for compatible media, including many H.264, HEVC and ProRes files. When necessary, FFmpeg creates a local working copy under `~/Library/Caches/Fjordcut`. The first conversion can take time and disk space. Original media is preserved.

The [import list](src/media.rs) includes MP4, MOV, MKV, MXF, WebM, AVI, MPEG-TS, MTS, WAV, AIFF, AAC, MP3, FLAC, Ogg, Opus, PNG, JPEG, HEIC, TIFF, WebP and GIF. The actual streams must be decodable. Encrypted media, proprietary camera formats and some codec combinations may fail. Fjordcut uses one video stream and the first audio track in each file.

| Export | Video and audio |
| --- | --- |
| MP4 | H.264, HEVC Main 10 or 10-bit AV1 with AAC |
| MOV | H.264 or HEVC Main 10 with AAC, ProRes 422 or 422 HQ with PCM |
| MKV | H.264 or HEVC Main 10 with AAC, VP9 or AV1 with Opus |
| WebM | VP9 or AV1 with Opus |
| AVI | MPEG-4 Part 2 with MP3 |
| GIF | Animated loop without audio |
| Audio mix | WAV, FLAC, MP3 or M4A with AAC |

Choose 480p, 720p, 1080p, 1440p or 2160p with landscape, portrait or square framing. Supported rates are 23.976, 24, 25, 29.97, 30, 50, 59.94 and 60 fps. Preview settings of 360p, 540p or 720p are independent of export resolution. The **YouTube** setting uses H.264 in MP4 with stereo AAC when audio is present. Keep the Mac awake with the lid open for long exports.

## Build and test

Fjordcut is written in Rust with a [Windows backend](docs/Windows.md) and native macOS integration for AVFoundation, Core Image, Metal and VideoToolbox. Builds and tests run locally. The current release was tested on an M1 Pro running macOS 26.3. See [development instructions](docs/Development.md) and the [English walkthrough](docs/English.md).

The screenshots come from the app’s window tests with an English example project. The test draws the rendered frame where macOS normally displays a separate video surface. The [sample artwork and audio](assets/README.md) are synthetic.

## License

The editor is available under the [MIT license](LICENSE). Keep the copyright notice and license text when redistributing it. The bundled [FFmpeg executable](THIRD_PARTY.md) includes x264 and x265 and is distributed separately under GPLv2. The release includes the corresponding source, build script and licenses for [Windows x64](https://github.com/perrness/fjordcut/releases/download/v0.1.6/Fjordcut-0.1.6-Windows-codec-sources.tar) and [macOS](https://github.com/perrness/fjordcut/releases/download/v0.1.6/Fjordcut-0.1.6-codec-sources.tar). Other components retain their own terms. See [FFmpeg’s legal information](https://ffmpeg.org/legal.html) for licensing and patent considerations.
