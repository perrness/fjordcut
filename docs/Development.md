# Building and testing Fjordcut

See [Windows builds and testing](Windows.md) for Windows x64. The instructions below cover the arm64 macOS desktop app. The Rust package is pinned to Rust 1.92.0. The build targets macOS 13 or newer. Local validation used an Apple M1 Pro running macOS 26.3. Older macOS releases have not been tested.

## Local build

Use an Apple Silicon Mac with the Apple command line tools, rustup (including rust-std), an arm64 Python 3, CMake, pkg-config, Meson and Ninja. Local codec builds used CMake 3.31 and Meson 1.9. Run from a clean checkout root.

~~~sh
scripts/build-app.sh
open dist/Fjordcut.app
~~~

Cargo reads Cargo.lock. On the first release build, scripts/build-codecs.sh fetches eight upstream source archives over HTTPS, verifies SHA-256 values, then builds an offline FFmpeg 9.1 executable and its codec libraries. Allow several minutes, disk space for intermediates and the compiler tools in PATH. Set JOBS=2 to limit codec compilation. The build runs locally without a developer account or hosted CI. After all resources are installed, the script uses an ad hoc signature to seal the entire application. A linker signature covers only the bare executable. This local signature binds the resources and Info.plist to the app. It provides no developer identity or Apple notarization. Downloads can still prompt [Gatekeeper](https://support.apple.com/en-us/102445) on first launch.

Build outside cloud-synced folders. If codesign reports Finder metadata on generated files, use a local checkout such as ~/repos/fjordcut. Leave macOS security settings enabled.

The script reuses target/distribute/ffmpeg and target/distribute/licenses. Run scripts/build-codecs.sh again to rebuild from the cached archives. Alternatively unpack the matching codec source asset, run its included build-codecs.sh and set FJORDCUT_CODEC_DIR to that directory. All compiler tools must still be installed. Python is used at build and test time.

For a development run, scripts/setup-media.sh prepares target/fjord-media from the same build or a local FJORDCUT_FFMPEG override. Runtime lookup checks this absolute override, a bundled sibling, the development folder, then /opt/homebrew/bin/ffmpeg. The app bundle always uses the release codec build. Keep an override unset when testing the packaged executable.

### Offline speech recognition

scripts/build-app.sh invokes scripts/build-speech.sh. For a Cargo build run the latter once alongside scripts/setup-media.sh. It verifies SHA-256 checksums for whisper.cpp 1.9.6, the Whisper large-v3-turbo Q5_0 model (574 MB), Silero VAD 6.2.0 (0.9 MB) and notices. It builds an arm64 command-line helper with CMake and embedded Metal shaders. The files are cached in target/fjord-speech under the selected Cargo target directory. The app bundles the helper in Contents/MacOS and the models in Contents/Resources/Speech. Run-time transcription works offline.

The editor and MCP share the same transcription job. AVFoundation and FFmpeg mix audible tracks in bounded windows to a private temporary 16 kHz mono WAV. Whisper writes a temporary JSON draft. These files are removed with each window. Only applying the draft stores text in the project. Each caption is a timed text layer, rendered on demand and editable with the usual controls.

### In-app updates

The app build fetches [Sparkle 2.11.1](https://github.com/sparkle-project/Sparkle/releases/tag/2.11.1) through scripts/setup-sparkle.sh. The script pins the archive by SHA-256 and verifies the framework. Ordinary Cargo builds omit the framework. Only a packaged desktop app can replace itself.

The desktop checks the latest stable GitHub release for both the matching Apple Silicon ZIP and appcast.xml. Clicking the badge starts Sparkle with a custom user interface. The app requires a signed feed, a matching version and download URL, and a valid archive signature before extraction. The public key ships in assets/Info.plist. Installing updates needs no signing account.

Run `scripts/test-updates.sh` in a logged-in Mac session to exercise the native updater. The test uses disposable app bundles, a loopback server and a temporary signing key. It checks signature failures, a mismatched download, cancellation, saving before restart, actual replacement, relaunch and installation on quit.

## Releases and local packaging

Merge completed changes into `main` and use the [manual GitHub Actions workflow](Releases.md) to release them together. It sets the package version, CFBundleShortVersionString and the increasing CFBundleVersion on the runner. Keep the original key in the publisher's login Keychain under the Sparkle account `no.fjordcut.editor`. Replacing it would break updates for installed copies. The Sparkle key is independent of Apple Developer ID and notarization.

After local verification, run scripts/package.sh on the publishing Mac. The script checks the public key against the Keychain, verifies the complete app before packing and after extraction, assembles the corresponding codec source and compares the unpacked tree. It then signs and verifies the ZIP and appcast. It keeps SHA256SUMS.txt in dist/release for the maintainer and never publishes anything.

The Mac app reads the feed from `https://github.com/perrness/fjordcut/releases/latest/download/appcast.xml`. Keep the signed files and their names unchanged. Only the ZIP is needed for a manual installation.

Before publishing, extract a fresh copy and run the checks below on it. A missing or invalid resource seal blocks a release. Gatekeeper policy is a separate check. Expect macOS to flag the lack of notarization on an ad hoc build. Test the downloaded ZIP on a separate Mac when possible. Do not remove the download quarantine or change global security settings.

~~~sh
/usr/bin/codesign --verify --deep --strict --verbose=2 Fjordcut.app
/usr/bin/codesign --display --verbose=2 Fjordcut.app
~~~

The MIT editor invokes FFmpeg as a separate program. Its version, configuration and copyright notice are in Contents/Resources/FFmpeg.txt. Contents/Resources/Licenses includes full license texts, Rust dependency notices and font licenses. See [third-party notices](../THIRD_PARTY.md). Do not substitute another binary without updating the notices and matching source. The Git tree excludes generated build products, standalone FFmpeg binaries and user projects. No DJI LUT is bundled.

## Tests

The first commands check formatting, lint the Rust targets and exercise the editing model, file storage and MCP protocol. The media script explicitly runs the native tests that are marked ignored in ordinary Cargo runs. AVFoundation, VideoToolbox, a logged-in Mac session and Metal access are needed.

~~~sh
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --release --locked
scripts/test-media.sh
~~~

To test the packaged binary as well as the app window, first build the app and then run the following command. The extra test build handles only its own window and temporary project. Production builds exclude the instrumentation.

~~~sh
FJORDCUT_BUNDLE="$PWD/dist/Fjordcut.app" UI_TEST=1 RUNS=3 FJORDCUT_BENCH_CLIPS=120 scripts/test-media.sh
~~~

The UI suite runs tests/catalog.py with a generated MP3 and synthetic API responses. It exercises the music browser, seek, download, A/B preview, undo, MCP parity, free-track checks and credits on a frozen export. It checks all decoded frames against a muted export and tries playback after swapping the MP3. The fixture reader is available only in ui-test builds. The [Windows music test](Windows.md#test-the-music-browser) uses the same sequence.

For a live check on either platform, use a disposable project, search for a mood, scroll past the first page, preview a song and choose **Similar**. Confirm the downloaded song plays offline, credits survive a move and only songs in the exported mix appear in **Copy credits**.

The UI suite also runs tests/agents.py against temporary Codex and Claude Code stand-ins. It clicks Connect, saves two comments, checks that saving started no client, processes the batch, checks replies through MCP, undoes and redoes the round directly in the thread list using the keyboard and native menus, and disconnects. It exercises text and optional contact sheets, cancellation, truncated and conflicting client output, a newer local edit and an external rewrite with the same revision and inode. A simultaneous media import and comment submission must persist as two separate undo steps. A conflicting write must recover the draft and pin on both reload and save as a copy. In English and Norwegian, the listening test clicks both copy buttons and passes the generated project argument to a local MCP client. It connects from the welcome screen and opens the nested one of two identically named projects. It also selects an existing connection after using a different one, opens both projects in succession and checks that a full page of old agent questions cannot interrupt a wait. It checks a pinned request, a follow-up in the same thread, two edits and replies, and cancellation of the next wait. The stand-ins use a private home folder and never contact a model.

The skill test clicks More info, selects each client in a separate temporary project, checks the destination before installation and compares the installed files with `skills/fjordcut`. It also checks that the movie and MCP settings stay untouched. To run it separately after `cargo build --release --locked --features ui-test`, use `python3 tests/agents.py target/release/fjordcut "$TMPDIR" skill`.

The same suite tests cancellation, client disconnect and timeout at five points in a 25 fps export. It pauses encoder setup, frame three, the first camera audio read at double speed, audio for WAV and video for VP9. It also pauses the first audio read during song analysis, then cancels, disconnects or waits for a timeout. Each test waits for a marker from the stalled worker. The marker, delay and shorter timeout exist only in ui-test builds.

Set FJORDCUT_BENCH_60=1 together with UI_TEST=1 to test separate HEVC Main 10 source files at 60 fps and verify a 4K60 export with a color change at the cut. This mode uses roughly 550 MiB of temporary media at 120 clips, derived from one short synthetic sequence. The default performance test repeats one 30 fps source. Set FJORDCUT_TEST_LUT to the absolute path of a compatible .cube file to include it in the media tests and benchmark.

Set SPEECH_TEST=1 to run the local Norwegian subtitle test. It uses the macOS Nora voice to synthesize two lines and checks the recognized words, timing, music handling, cancellation, undo, stale revisions and the pixels of a decoded export. This test requires the voice to be installed. No microphone or remote client is involved.

For an additional interoperability test, use a local Python environment with the official MCP SDK and jsonschema. Pass SDK_TEST=1 to the media script. The SDK is optional and is never required to use the application or its server.

~~~sh
python3 -m venv target/test-client
target/test-client/bin/python -m pip install 'mcp==1.30.0' jsonschema
PATH="$PWD/target/test-client/bin:$PATH" SDK_TEST=1 scripts/test-media.sh
~~~

The tests synthesize short HEVC Main 10, AVC, MXF, MKV, WebM, AVI and audio sources, a rotating portrait fixture, GIFs, PNGs and a 3D LUT. They decode exports again to check pixel colors, frame counts, rotation, codecs and the frequencies of the mixed audio. They check cancellation, output collisions, stale edits, preview frames, undo across clients and generated JSON schemas. The 4K layer test checks every frame as a full-screen graded shot becomes an inset. It also checks the underlying picture and audio on either side of the cut. A separate render test covers rotation, overlapping layers, LUT coverage and black side bars. A 20-frame brightness ramp tests every supported frame rate, both alone and repeated three times. The test checks source timestamps, decoded order, both cuts, reported frame count and preview samples on either side of each cut. It grades a single frame, removes or moves it, then checks every frame again. At 59.94 fps it also checks one-frame PNG and video layers at two opacity levels and follows two comments through reopening, trimming, splitting and undo. A separate test compares all audio samples before and after a visual edit on a cut with AAC and delayed PCM camera audio. A desktop test steps through all 60 pictures in both directions at 59.94 fps.

The speed tests split a half-speed clip at 333 ms and check frame 10 of a 30 fps export, feedback, both ripple trims and undo. Five more cases at 0.25×, 0.5×, 1.9×, 2.25× and 4× compare decoded frames and PCM before and after five splits. A 437 Hz test tone checks pitch in the file and a bounded MCP audition.

The audition check compares the PCM from a temporary mix with the committed result, including a silent interval, a replacement and undo. The feedback tests use two protocol clients, a live desktop window, request cancellation, a resource subscription and an annotated frame.

For optional codec comparisons, tests/quality.py takes a Fjordcut executable, the fixture root used with tests/workflow.py, its relative project filename, previous and current FFmpeg paths and an optional older Fjordcut executable. Set FFMPEG to the same independent decoder for both trials. The comparison checks two 60-frame renders per codec against a ProRes HQ reference at 854 × 480, matching by frame index. It rejects a drop in median SSIM above 0.005 or a score below 0.96 on this synthetic fixture.

The desktop test sends pointer and keyboard events to the app's egui loop. It exercises handbook search, keyboard focus, playback in both directions, range looping, A/B music trials, AppKit menu actions, copying and pasting clips and text, resuming a saved edit, named versions, notes, relinking files and placing and grading an inset. The performance check measures the playback clock, frames completed by Core Image, exact seek callbacks, paused exposure changes and the time from a split or trim to a new frame. Each split and trim series includes three edits alternating with three reversals. These timings exercise the preview path and exclude disk saves. The desktop tests also remove a clip through MCP during a drag, verify conflict handling and check keyboard zoom at minimum window size. The timings exclude physical display latency. Performance depends on codec, storage, thermal load, effects and hardware.

### Claude Desktop extension

The editor generates a local `Fjordcut.mcpb` under the app state folder in `extensions` when the user clicks Install. Claude Desktop supplies Node to run the small launcher. It starts this installation of Fjordcut with `mcp --desktop` and pipes the host's JavaScript streams to the child. Inheriting the host's file descriptors can leave Claude waiting for the first response. Do not publish or redistribute this machine-specific bundle. Its 512 px icon comes from `assets/Fjordcut.icns`.

While the panel is open, Fjordcut checks its own installed copy under `Claude Extensions/local.mcpb.fjordcut.fjordcut` and its corresponding enabled setting. This is a best-effort check of local files. Claude owns the installation and reports server health. Check on Windows with no default app for `.mcpb`, first with the Claude Desktop execution alias available and then with no desktop launcher. The first should open Claude and the second should show manual steps without a Windows app chooser. Cancel once, install, disable and remove the extension in Claude and verify the panel follows each change. Repeat on macOS using the app's bundle ID. Move Fjordcut and check that **Update extension** produces a bundle for the new path.

The `UI_TEST=1` run includes the extension flow. With Node on PATH it launches the generated bundle against a disposable movie and checks preview, file changes, revocation and undo. Without Node it tests the desktop server directly. The smoke build suppresses external installation when `FJORDCUT_SMOKE_DIR` is set. For a manual check, use a normal build, install the generated file in Claude Desktop, then share a sample movie. Check that Claude can edit it, that stopping sharing blocks new requests and that the ChatGPT guide leaves client settings alone until Connect is clicked.

### Long-form and agent checks

Set VLOG_TEST=1 for a complete four-hour scan and 20-minute edit through stdio. VLOG_EXPORT=1 also renders and independently decodes every frame of the 20-minute result. Add VLOG_UHD=1 for a 3840 × 2160 HEVC Main 10 source at 30 fps and a 4K H.264 export. This optional check may take tens of minutes. The faster alternative uses a low-resolution 2 fps source and a 720p24 output. The scenes repeat to bound storage. These are timing, picture and workflow fixtures with known black intervals. They cannot establish story quality on real camera material.

~~~sh
FJORDCUT_BUNDLE="$PWD/dist/Fjordcut.app" VLOG_EXPORT=1 VLOG_UHD=1 scripts/test-media.sh
~~~

The test reviews all 150 rendered shot centers in pages of up to 50. It compares compact responses with detailed ones from the same cut and checks shot IDs, chapter markers, target duration and revisions. To measure only JSON text with the o200k_base encoding, make tiktoken and a cached o200k_base vocabulary available to the Python test interpreter and set TOKEN_TEST=1. This comparison excludes image tokens, prompts, client-specific formatting and model output. It does not measure a complete conversation.

**Try sample project** is available when the example clips are installed. The build script creates the short clips from assets/fjord.png and assets/coast.png. For a plain Cargo build, run scripts/setup-media.sh and scripts/build-example.sh first. The example command writes only to a fresh subdirectory of an existing destination. The local test creates two distinct copies, reads one through MCP and verifies timing, the library, preview, picture and audio after a full HD export.

## Architecture

- The Rust project model and revisioned store are shared by the editor, terminal interface and MCP. The store uses atomic replacement, a sibling lock and optimistic revision checks. Format 3 stores the layer stack and each overlay's layer ID. It retains format 2's plain JSON edit and independent gzip entries for undo and redo. A key for each history state lets the editor follow the same layer and selection across saves, undo and redo, even if another client edits the project. Restoring a named version starts a new sequence because item IDs may be reused. Named versions carry recent state keys and the first unused item and layer IDs at each step, without copying undo entries. A shared ancestor identifies which items and empty layers can stay selected after the edit history branches. Formats 1 and 2 migrate on write. Earlier clients reject format 3 so they cannot show hidden content or discard layer settings. Named versions are separate .fjord files and survive history pruning. Player position and timeline zoom are local state, independent of the shared edit.
- The edit file uses millisecond labels. Video rendering recovers rational frame boundaries, including NTSC rates. Repeated, whole-frame cuts preserve their natural durations within half an output frame of the edit clock. A boundary map keeps player seeks and agent previews on the same side of those cuts. Adjacent pieces share a source clock. A split retains the difference between the source marks and edit duration until a piece moves independently. Comments on a frame or between frames use the same timeline mapping in both directions. Clips that start between frames retain their subframe start. Visual edits preserve uninterrupted camera audio when gain and fades allow. Sound, graphic and marker placements keep their millisecond times.
- The desktop interface uses egui and wgpu with Metal. Workers prepare scenes, thumbnails, waveforms and imports. During visual changes the preview can reuse the existing AV composition and update just the affected instructions. Scrubbing clip edges uses one graded source. Overlapping video layers use separate AVFoundation tracks. Sequential cutaways can reuse a track. The compositor keeps the original alpha mask when a color cube maps black to a brighter color.
- Objective-C adapters in native/ bridge AppKit, AVFoundation, VideoToolbox, Core Image and Core Text. Playback uses an AVPlayerLayer. Preview frames, playback and export use the same compositor. Rust computes the combined color tables. Primary adjustments and the four smooth curves are evaluated using cached transfer functions, then combined with the camera LUT in one color cube. Scopes sample a single pending preview buffer at up to 10 Hz, separately from export.
- The background scanner reuses a thumbnail generator per source. [Vision image classification](https://developer.apple.com/documentation/vision/vnclassifyimagerequest) supplies optional subject labels. Candidate ranking and duration allocation run locally. A beat grid can be estimated from a bounded 10 ms peak envelope. The server retains one scan and one dry-run recipe per session.
- Live playback uses the system pitch processor. During export and MCP audio review, AVFoundation decodes retimed camera sound at its original speed. FFmpeg receives stereo PCM over a pipe and adjusts tempo in stages between 0.5× and 2×. This avoids stalls in offline reading of scaled tracks. The temporary PCM file preserves leading silence. An audition processes just the requested part with up to 250 ms of extra context on each side. The mix retains the original fade positions.
- H.264, HEVC and ProRes use AVAssetReader and AVAssetWriter. An export that stalls during setup or stops delivering samples can be cancelled and times out after about 60 seconds without progress. The same limit applies to camera audio processing at altered speeds and to reading audio or frames for FFmpeg. A worker keeps its own file descriptor. If a read fails or times out, Fjordcut stops the encoder without waiting for the worker to close the pipe. The timeout excludes finalizing the file on disk. A late system response cannot publish an unfinished file. MKV can reuse the AVC or HEVC stream. Additional video codecs receive uncompressed frames from the compositor and a temporary 48 kHz stereo mix. Final files are moved into place without overwriting any existing file. Conversion and export require sufficient local disk space. A [macOS process activity](https://developer.apple.com/documentation/foundation/processinfo/beginactivity(options:reason:)) requests idle sleep prevention for native export. Scans and review calls allow idle system sleep.
- The stdio server resolves project and media paths under a folder chosen at startup. FFmpeg import gets an open file descriptor and a restricted input protocol list. Project state overrides for isolated tests are FJORDCUT_STATE_DIR and FJORDCUT_CACHE_DIR.

## Terminal interface

~~~sh
bin="$PWD/dist/Fjordcut.app/Contents/MacOS/fjordcut"
"$bin" --help
"$bin" example "$HOME/Movies"
"$bin" inspect "$HOME/Movies/Reise/Reise.fjord"
"$bin" export "$HOME/Movies/Reise/Reise.fjord" "$HOME/Movies/Reise/Reise.mp4" 2160 hevc10 high
"$bin" mcp --root "$HOME/Movies/Reise"
~~~

The last command starts an MCP process expecting newline-delimited JSON-RPC on standard input. For a client that launches it automatically, follow the [setup guide](MCP.md).
