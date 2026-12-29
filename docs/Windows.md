# Fjordcut on Windows

Under **Assets** in the [latest release](https://github.com/perrness/fjordcut/releases/latest), download the file ending in `-Windows-x64.zip`. It targets 64-bit Intel and AMD PCs running Windows 10 or 11 with a Direct3D 12 or Vulkan graphics driver. The executable has no Windows Authenticode certificate. The in-app updater verifies releases separately. Windows may show an unknown publisher warning. Download from the official release and keep system protections enabled.

## Start editing

1. Right-click the ZIP and choose **Extract All**. Put the extracted **Fjordcut** folder on a local drive.
2. Open **Fjordcut.exe**. Keep **bin**, **Resources** and **Licenses** beside it. No separate Python, FFmpeg or model installation is required.
3. Choose **Try sample project** and a writable folder. Press **Space** to play the 12-second film. Press **Ctrl+I** to import, **Ctrl+Z** to undo and **Ctrl+E** to export. **F1** opens the built-in manual.
4. Use **Menu → Timeline → Generate Subtitles…** for offline subtitles. The bundled Whisper Turbo and Silero models run on the CPU. The app selects the AVX2 executable on compatible processors. Transcription time depends on the processor.

Windows uses the same editing tools and project format as the Mac release. The viewer uses wgpu and WASAPI. Bundled FFmpeg programs handle video decoding and encoding on the CPU. Playback and export speed can differ from a Mac with hardware encoding. When exporting with audio, allow about 12 MB of extra space on the destination drive for every minute of the movie, including sections at normal speed. Title fonts and color rendering can differ slightly between platforms. The footage scanner measures properties such as motion, sharpness and brightness. Apple Vision subject labels are available on macOS only.

In builds from main, choose **Ctrl+E → Mobile 9:16** for a 1080 × 1920 MP4 for Reels, Shorts or TikTok. To frame shots individually, choose **Adjust in a mobile copy**, select **Fill** and drag the picture in the viewer. **Ctrl+Z** undoes the drag. For a moving subject use **Clip → Track subject**, click a distinctive detail, then choose **Start tracking**. Scrub the preview and choose **Apply tracking**. The saved motion works on both platforms.

### Music in builds from main

Choose **Find music** in the library or **Menu → Timeline → Find Music…**. Search and downloads use Windows' system `curl.exe` over HTTPS. Click a waveform to preview, choose **Download** and **Try in film**, then press **Enter** to keep your choice. The local MP3 plays through the bundled decoder and WASAPI. For personal, non-commercial social posts, choose **Copy credits** when exporting and paste the text into the description. See [Free To Use licensing](https://freetouse.com/license) and the [agent workflow](MCP.md#find-music-for-a-movie).

In deeply nested folders, Fjordcut may shorten the MP3 filename to keep the song accessible to the editor and MCP. The library and credits retain the full title and artist names. If the path is still too long, move the project to a shorter path, reconnect the originals and retry the download.

### Move a Mac project to Windows

Copy the .fjord file, its .fjord.history folder, the original recordings, graphics, music and LUTs. Keep a separate backup. Open the copied project, click its name and choose **Find missing files in a folder**. Choose the folder with the originals and review the proposed matches. Repeat for other folders, or reconnect a renamed item from its library menu. The project stores absolute paths. Save the Windows copy separately so the Mac copy retains its original locations. Mac 0.1.5 cannot open projects with Windows file paths.

### Updates and local data

**Upgrading from 0.1.5?** Quit Fjordcut and extract the latest ZIP to a fresh local folder you can write to. Keep the whole folder, including Fjordcut.files.json. This is the one manual upgrade.

From 0.1.6, click **Update available** in the title bar. The download runs inside Fjordcut. You can cancel the download or close the dialog and continue editing. Fjordcut verifies the publisher's signature and checks the entire ZIP before extracting it. When **Ready to restart** appears, choose **Install and restart** to save and reopen the project. Wait for imports and exports to finish first. Alternatively, quit normally to install without reopening anything. Keep at least 2 GB free on the app drive.

Choose **Menu → Check for Updates…** to check manually or turn off automatic checks. By default the app checks GitHub on startup and every 12 hours, retrying after an hour if the check fails. Close other copies before installing. If the app folder is read-only or its packaged files were modified, extract a fresh official ZIP into a separate writable folder.

Projects live where you save them. Preferences and recent project information are under %LOCALAPPDATA%\Fjordcut. Work in a local folder outside OneDrive or other sync services. If a provider marks a file as a cloud placeholder or reparse point, copy the project and media into an ordinary local folder first.

### Optional agent connection

Open **AI assistant** in a build from main. Choose **Install** for [Claude Desktop](https://claude.com/download) and approve the local extension in Claude. Fjordcut starts Claude Desktop directly without changing the default app for `.mcpb` files.

If no prompt appears, follow the instructions in the panel or click **Show help**. Open **Extensions** in Claude and drag the file from **Show Fjordcut.mcpb** onto that page. To use the file picker instead, follow these steps.

1. In Fjordcut, click **Copy file path**. In older builds, cancel **Open with** and use `%LOCALAPPDATA%\Fjordcut\extensions\Fjordcut.mcpb`.
2. Open Claude from the Start menu. Under **Settings → Desktop app**, click **Manage** next to **Extensions**. Older versions use **Settings → Extensions**.
3. Choose **Advanced settings → Install Extension**, paste the path into **File name** and approve the installation. See [Claude's extension guide](https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop).

When Fjordcut detects the installed extension, **Manage** opens Claude's Extensions page. Choose **Configure** next to Fjordcut there. Check **Local MCP servers** for connection errors. If you move the portable folder or the launcher changes, choose **Update extension** in Fjordcut and approve it in Claude. **Share movie** grants access to one open movie. **Show setup** for ChatGPT explains how to connect the folder to Codex.

After switching Claude Desktop editions, check **Extensions** in your current app. If Fjordcut cannot tell which of several profiles is active, **Install** stays available. If Fjordcut shows **Installed** but is missing from Claude's list, choose **Update extension** if available. Otherwise, choose **Manage → Create new installation file** in Fjordcut and follow the manual steps above.

For Codex or Claude Code, choose **AI assistant → MCP settings**, select the folder containing your project and media, then choose **Connect** for Codex or Claude Code. Open that folder in a new session of your client. Reconnect after moving the app or project. For **Process comments**, Fjordcut looks for a native `codex.exe` or `claude.exe` in local installation folders, including `%USERPROFILE%\.local\bin`. You can also use a connected MCP session to handle comments. See the [MCP guide](MCP.md) for project access and editing commands. In 0.1.6, copy the command from **MCP** and run it in PowerShell.

## Build from source

Develop macOS and Windows together on `main`. The manual release workflow cross-compiles Windows x64 on an Apple Silicon Mac from the same commit as the Mac app.

For the original Windows packages, see the source for [0.1.5](https://github.com/perrness/fjordcut/tree/4e062ed9f72646453feb6e4b97e143a4faa1fce0) or [0.1.6](https://github.com/perrness/fjordcut/tree/c47531c67cc36f21261ef580a85009ac8f5b3ff4). The tags for those versions identify the Mac builds. <!-- release-source -->

Install Xcode command line tools, Rust 1.92.0, Python 3.10 or later, pkg-config, CMake 3.31, Ninja, Meson 1.9, NASM 3.02 and Wine with x64 support. Add the bin directory from [LLVM-MinGW 20261215 for macOS](https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/llvm-mingw-20261215-ucrt-macos-universal.tar.xz) to PATH. The archive SHA-256 is b4351e7d29b9b0a706802a29e9006b0c617e06608d8d781d521d463c783bf46c.

Run these commands at the root of the checkout.

    rustup target add x86_64-pc-windows-gnullvm
    cargo fetch --locked --target x86_64-pc-windows-gnullvm
    scripts/build-windows.sh

The builder downloads pinned codec sources and speech assets, verifies their SHA-256 values and builds static Windows executables. It uses a host FFmpeg with libx264 for the editable example. Set FFMPEG to the absolute path of an existing host binary to skip building the Mac helper. Set WINEPREFIX to an isolated Wine prefix for version and encoder checks. The package and hashes are written under dist/release.

To rebuild FFmpeg and FFprobe alone, extract the matching `-Windows-codec-sources.tar` from [GitHub Releases](https://github.com/perrness/fjordcut/releases) and run the adjacent build-windows-codecs.sh with the tools above. It reads all nine archives from sources and writes ffmpeg.exe and ffprobe.exe beside the script. Set FJORDCUT_WINDOWS_CODECS to that folder when building the app to reuse both helpers.

## Publish a signed update

Use the [manual release workflow](https://github.com/perrness/fjordcut/blob/main/docs/Releases.md) on main. It signs the version, ZIP length and SHA-256 and publishes the Windows ZIP, signed JSON and matching codec sources alongside the Mac files. Use a higher version for each update. Do not repack the signed ZIP or edit its JSON. The Windows updater checks the 20 most recent releases for a newer signed Windows build.

## Run Rust tests on Windows

[Checks](https://github.com/perrness/fjordcut/blob/main/.github/workflows/checks.yml) runs the shared and Windows-specific Rust tests on a Windows x64 runner. To run them locally, use an x64 Visual Studio developer shell with the Windows SDK (`rc.exe`) and Rust via rustup. From the repository root, copy the subtitle font, FFmpeg and FFprobe from an extracted Fjordcut package and run the suite in PowerShell.

    $app = 'C:\Apps\Fjordcut'
    $deps = 'target\release\deps'
    New-Item -ItemType Directory -Force "$deps\Resources\Fonts", "$deps\bin" | Out-Null
    Copy-Item "$app\Resources\Fonts\NotoSansCJKsc-Regular.otf" "$deps\Resources\Fonts"
    Copy-Item "$app\bin\ffmpeg.exe", "$app\bin\ffprobe.exe" "$deps\bin"
    cargo test --release --locked

## Test the music browser

Use a logged-in Windows session with an audio output and the extracted app folder above. The test uses generated media, simulated catalogue responses and a fresh project. It clicks through two pages, listens and seeks, downloads a free track and compares the result with MCP. It also checks that a replaced MP3 is rejected and compares every exported frame with and without music.

    cargo build --release --locked --features ui-test
    New-Item -ItemType Directory -Force 'target\release\bin', 'target\release\Resources\Fonts' | Out-Null
    Copy-Item "$app\bin\ffmpeg.exe", "$app\bin\ffprobe.exe" 'target\release\bin'
    Copy-Item "$app\Resources\Fonts\NotoSansCJKsc-Regular.otf" 'target\release\Resources\Fonts'
    $env:FFMPEG = "$app\bin\ffmpeg.exe"
    $folder = New-Item -ItemType Directory (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
    python -X utf8 tests/catalog.py 'target\release\fjordcut.exe' $folder.FullName

## Test a package

On Windows, extract the ZIP. From the repository run the following in PowerShell with Python 3 installed. Substitute the location of the extracted folder.

    python -X utf8 tests/windows.py 'C:\Apps\Fjordcut'

Add **--full** to also test UHD, other codecs, layers, sound, feedback and frame timing. This test uses a temporary folder and synthetic media. It checks the example, project relinking, MCP, export, decoding and the installed executable. To check sound and graphics on your hardware, play the example, drag the playhead across a cut and export the movie. Compare the title and mix in the exported movie with the preview.

To test the updater on Windows, build a test editor with `cargo build --release --locked --features ui-test` and use Python 3.11 or later. Keep the signed JSON beside the ZIP.

    python -X utf8 tests/windows_updater.py 'C:\Downloads\Fjordcut-0.1.6-Windows-x64.zip' 'target\release\fjordcut.exe'

The test serves a release over loopback to an isolated older editor. It checks rejection of modified downloads, cancellation, install on quit and restart into the saved example project. Only the test editor supports this local feed.

For Rust tests built on the Mac with `cargo test --no-run --release --locked --target x86_64-pc-windows-gnullvm`, copy the bundled Noto font into `Resources/Fonts` and both ffmpeg.exe and ffprobe.exe into `bin` beside the test executables. The three ignored render tests use local media generated by tests/fixtures.py.
