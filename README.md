# Fjordcut

A local video editor for Windows x64 and Apple Silicon Macs. Cut a trip by hand, ask Codex or Claude Code for a rough cut, or switch between the two in the same project.

**[Latest download and release notes](https://github.com/perrness/fjordcut/releases/latest)** · [Manual](docs/Manual-en.md) · [Shortcuts](docs/Manual-en.md#shortcuts) · [Norwegian manual](docs/Manual-no.md)

> **On `main`** — [Build from source](docs/Development.md#local-build) to use **Connect**, **Copy listening prompt** and **Process comments**. The app ZIP for 0.1.5 or 0.1.6 uses the earlier [MCP setup](https://github.com/perrness/fjordcut/blob/v0.1.5/docs/MCP.md).

![Fjordcut showing the library, a travel film in the viewer, color adjustments and a five-track timeline](docs/editor.png)

## Install and open

### Windows

Under **Assets**, download the file ending in `-Windows-x64.zip`. Choose **Extract All** on the ZIP, open the extracted **Fjordcut** folder and run **Fjordcut.exe**. Keep the other files and folders beside it. Windows may show an unknown publisher warning on first launch. If you have 0.1.5, extract the new ZIP to a fresh writable folder once. From 0.1.6, click **Update available** to download and verify a signed update inside Fjordcut. Choose **Install and restart** to save and reopen your project or keep working and install on quit. Use **Menu → Check for Updates…** for a manual check. See [Windows setup, shortcuts, project transfer and build instructions](docs/Windows.md).

### Mac

You need **Apple Silicon and macOS 13 or later**. Under **Assets**, download the file ending in `-macOS-arm64.zip` (about 570 MB). It includes Whisper Turbo for offline subtitles.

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

If you downloaded 0.1.0 or 0.1.1 and saw a **damaged** alert, replace the old app with the latest version. Those builds lacked a signature covering the full bundle. If macOS reports that a current download is damaged, stop and get a fresh copy from [GitHub Releases](https://github.com/perrness/fjordcut/releases/latest). Keep system protections enabled.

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

In a build from `main`, choose **Find music** to browse [Free To Use](https://freetouse.com/music). Filter by mood, click a waveform to listen, or try **Similar**. **Download** adds the MP3 to Music and saves it beside the project for offline editing. The online catalogue needs no account or key. Only free tracks are available.

Choose **Try in film** or press **U** to audition a local track. Choose the start and set its volume. **A** plays the current mix and **B** previews the proposed change. Press **Enter** to apply or **Esc** to cancel.

Ask your connected agent to [find music for a movie](docs/MCP.md#find-music-for-a-movie) or [cut to your selection](docs/MCP.md#cut-to-music). It can choose several songs for a long film. Fjordcut analyzes beats and energy locally using each song’s trim and position. For Claude Desktop, allow music search and downloads before sharing the movie.

The [free license](https://freetouse.com/license) covers personal, non-commercial social posts with attribution. Use **Copy credits** at export and paste the result into the post description. Credits stay out of the video. Commercial apps that offer music discovery need separate rights under the [developer terms](https://freetouse.com/blog/royalty-free-music-api-for-the-apps-you-build).

## Color grading and DJI footage

![Color wheels for Lift, Gamma, Gain and Offset alongside the waveform and vectorscope](docs/grading.png)

For D-Log or D-Log M, choose **Color → Camera LUT → +** and import a 3D `.cube` matching the camera and recording profile. Check [DJI’s LUT library](https://www.dji.com/lut) or [Osmo Pocket 3 downloads](https://www.dji.com/osmo-pocket-3/downloads). Camera LUTs are supplied by the user. Apply the technical conversion only to clips recorded with that profile.

- **Basic** applies the camera transform first. Choose a starting look, then adjust exposure, contrast, saturation, warmth, tint, shadows, highlights and vignette. Double-click a slider to reset it. Use **V** to compare against the original.
- **Wheels** adjusts Lift, Gamma, Gain and Offset. Drag inside a wheel to change its color balance and below it to adjust the level. A three-color palette can set the shadows, midtones and highlights.
- **Curves** provides a master RGB curve and individual red, green and blue curves. Add a point with a click, drag to adjust and right-click an interior point to remove it.
- **Presets** saves editable grades in the project, including the camera LUT. Copy a clip and use **⌥⌘V** to paste just its grade onto selected clips.
- **G** shows the waveform, RGB parade or histogram alongside the vectorscope. These scopes sample the composited preview, including titles. Use them as a guide.

The project uses Rec.709 SDR. HEVC Main 10 offers 10-bit output. HDR mastering and automatic detection of log profiles are outside this version. Supported LUTs have 2 to 65 points per axis and a normalized 0–1 domain.

## Edit with an AI assistant

In a [build from main](docs/Development.md#local-build), open **AI assistant** in the editor or on the welcome screen.

- **Claude Desktop** — Click **Install** and approve the Fjordcut extension in Claude. If no prompt appears, follow the steps in the panel or click **Show help**. Once installed, **Manage** opens Claude’s Extensions page. Click **Share movie** in Fjordcut, close the panel and ask Claude to edit your movie. Sharing ends when you stop it, close the movie or switch projects. Import and export in Fjordcut.
- **ChatGPT** — Click **Show setup** for instructions. Connect Codex to the project folder and open that same folder in a new local Codex chat in the ChatGPT desktop app. This gives Codex access to the whole folder.

### Use Codex or Claude Code with a project folder

Open **MCP settings**, choose a folder that contains your project and media and click **Connect** beside **Codex** or **Claude Code**. Open that folder in a new local session in your client. Approve the folder and Fjordcut if prompted. The client starts the [MCP server](docs/MCP.md#mcp-reference) automatically. No Terminal commands are needed.

**Configured** means the folder contains the setup file. **Active session** means a client has started the server. **Disconnect** removes the entry for future sessions. Close any running sessions in your client as well. Settings are local to the folder and include absolute paths, so check them before sharing it.

Choose a target duration, pace and look. Use **Copy edit brief** or try a request like this.

> Cut these four hours into a 20-minute travel vlog for YouTube. Open with eight seconds at the summit, rewind to the ferry and end quietly by the water. Keep the shadows cool, the highlights warm and skin tones natural. Save a version before replacing any shots. Show me a contact sheet before exporting.

Fjordcut scans samples locally. An agent can inspect selected moments, plan chapters, preview a storyboard and apply the plan by ID. This keeps most frame data and edit lists out of the conversation. Sampling can miss an important moment, and subject labels can be wrong. Review the pacing, dialogue and music before exporting.

### Give live feedback to Claude Code or Codex

1. With the film open, click **AI assistant → MCP settings → Copy listening prompt**. You can also find it under **⇧R**. Paste it once into your connected session. The prompt identifies your project and asks the agent to handle both existing and new requests.
2. Look for **MCP listening** in the toolbar. Right-click the viewer, type “hold this shot a little longer” and press **⌘Enter**. Keep watching. The agent can edit the shot and reply in the same thread. Use **⇧R** to read the reply or follow up.
3. Stop the request in your client when you finish. Listening uses saved text comments. It never turns on your microphone.

The indicator appears while the agent is waiting for a comment. It can disappear while the agent works or needs approval. If it stays off, check the client. Your comments stay in the project even if the session ends. [See the listening prompt and troubleshooting steps](docs/MCP.md#listen-while-you-watch).

![MCP listening while the editor marks a frame and asks for a longer shot](docs/feedback.png)

### Review the cut in one pass

1. Right-click the picture, write “hold this shot a little longer” and press **⌘Enter**. Keep watching and leave more comments. For a range, press **I**, **O**, then **R**.
2. Open the speech bubble or press **⇧R**. Pick **Codex** or **Claude Code** and click **Process 3 comments**. The count follows your open threads. This starts your local client for a single review.
3. Read the replies in the same threads. **⌘Z** undoes the entire round. **⇧⌘Z** restores it.

![Reviewing three open comments together in Fjordcut](docs/review.png)

This button runs your signed-in local client directly. You can use it without a listening session or an MCP setup file. It sends comment text and clip settings. Enable **Include a contact sheet** for small marked stills. Keep the film unchanged while it runs. Cancelling, an invalid reply or a conflicting edit leaves your requests open.

Quick review adjusts timing, color, framing, audio levels, titles and overlays on the marked items. A pin identifies the subject. Grading applies to the clip or layer. For a new cut, media search or export, ask the connected client to use the full set of MCP tools.

Use a dedicated folder for each project. Your client may share text, file names, frames and audio excerpts with its provider. Its privacy settings, account requirements and fees apply. See the [agent guide](docs/MCP.md#mcp-reference).

## Save, undo and reconnect

Fjordcut autosaves. **⌘S** saves immediately. **⌘Z** and **⇧⌘Z** undo and redo across sessions. Use **⌥⌘S** to save a named version before a large change. Restoring one is a single undo step. **⇧⌘S** saves a copy.

Back up the original media, the `.fjord` file and the adjacent `.fjord.history` folder together. Projects reference original files by path. They keep up to 40 history steps within a 32 MiB file limit. A source or timeline can be up to 24 hours long.

Click the project name and choose **Find missing files in a folder** to reconnect moved footage. Right-click a library item to reconnect a renamed file. Check the matches before accepting them.

## Formats

In builds from `main`, choose **Export → Mobile 9:16** for a 1080 × 1920 MP4 for Instagram Reels, YouTube Shorts or TikTok. Scrub the preview to check the crop. For individual adjustments choose **Create mobile copy** above the viewer, then drag the picture in each shot. To follow a moving person, choose **Clip → Track subject**, click a distinctive detail in the original frame and review the crop before applying it. A [connected agent](docs/MCP.md#follow-a-moving-subject) can also track a subject without splitting the shot.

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

Fjordcut is written in Rust with a [Windows backend](docs/Windows.md) and native macOS integration for AVFoundation, Core Image, Metal and VideoToolbox. See the [development instructions](docs/Development.md), [manual release workflow](docs/Releases.md) and [English walkthrough](docs/English.md).

The screenshots come from the app’s window tests with an English example project. The test draws the rendered frame where macOS normally displays a separate video surface. The [sample artwork and audio](assets/README.md) are synthetic.

## License

The editor is available under the [MIT license](LICENSE). Keep the copyright notice and license text when redistributing it. The bundled [FFmpeg executable](THIRD_PARTY.md) includes x264 and x265 and is distributed separately under GPLv2. Each [release](https://github.com/perrness/fjordcut/releases) includes the corresponding source, build script and licenses in the matching `-codec-sources.tar` archive. Other components retain their own terms. See [FFmpeg’s legal information](https://ffmpeg.org/legal.html) for licensing and patent considerations.
