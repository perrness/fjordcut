# Third-party notices

Fjordcut's own code is available under the MIT license in LICENSE. Other components keep their own licenses. The application and the programs it uses come without warranty.

## FFmpeg

Fjordcut starts a separate, replaceable FFmpeg executable with ordinary command-line arguments. It communicates through files and pipes. The editor does not link to FFmpeg libraries. An absolute FJORDCUT_FFMPEG path selects another compatible executable.

Both packages include [FFmpeg 9.1](https://ffmpeg.org/), copyright 2000–2026 the FFmpeg developers. This build enables GPL components, including x264 and x265, and is distributed under the GNU General Public License version 2. See FFmpeg.txt (in Licenses on Windows) for the configuration and upstream notice and Licenses/FFmpeg-GPL-2.txt for the full license. No nonfree components are enabled. The executable was built from unmodified source archives.

The complete corresponding source is a separate download named **Fjordcut-0.1.6-codec-sources.tar** for macOS or **Fjordcut-0.1.6-Windows-codec-sources.tar** for Windows next to the app in the [same GitHub release](https://github.com/perrness/fjordcut/releases/tag/v0.1.6). Each archive contains the upstream sources, licenses and the build script. The Windows build also includes FFprobe and zlib. Keep this source available alongside the executable if you redistribute it. Changes to GPL-covered components require corresponding changes to the source you provide.

The executable includes the following libraries. The license texts and patent notices are in Licenses.

- [x264](https://www.videolan.org/developers/x264.html), revision b35605ace3ddf7c1a5d67a2eb553f034aef41d55
- [x265](https://github.com/Multicorewareinc/x265), version 4.4
- [LAME](https://lame.sourceforge.io/), version 4.1, used to encode MP3 audio
- [Opus](https://opus-codec.org/), version 1.6.1
- [dav1d](https://code.videolan.org/videolan/dav1d), version 1.6.0
- [libvpx](https://github.com/webmproject/libvpx), version 1.17.0
- [SVT-AV1](https://gitlab.com/AOMediaCodec/SVT-AV1), version 4.3.0
- [zlib](https://zlib.net/), version 1.4 on Windows

The Windows package includes the LLVM, MinGW-w64 and winpthreads notices under Licenses. Apple frameworks are supplied by the operating system. Software licenses do not provide blanket permission for patented technologies, music, video, camera profiles or other third-party content.

## Optional music catalogue

Fjordcut uses the [Free To Use API](https://freetouse.com/api) when you browse or download music. No catalogue recordings are bundled. The [Free To Use License](https://freetouse.com/license) covers the selected tracks separately. For personal, non-commercial social posts, include the titles, artists and source link from **Copy credits** in the description. Commercial apps and commercial content need separate rights. See the [developer guidance](https://freetouse.com/blog/royalty-free-music-api-for-the-apps-you-build).

## Local speech recognition

The application runs [whisper.cpp 1.9.6](https://github.com/ggml-org/whisper.cpp/tree/v1.9.6) as a separate executable. The bundle includes its license and dependency notices in Licenses/whisper.cpp-LICENSE.txt.

Two models are installed in Contents/Resources/Speech on Mac and Resources/Speech on Windows. Each is available under the MIT license.

- [OpenAI Whisper large-v3-turbo](https://huggingface.co/openai/whisper-large-v3-turbo), [GGML Q5_0 weights](https://huggingface.co/ggerganov/whisper.cpp/blob/main/ggml-large-v3-turbo-q5_0.bin). See Licenses/Whisper-LICENSE.txt.
- [Silero VAD](https://github.com/snakers4/silero-vad), [GGML 6.2.0 weights](https://huggingface.co/ggml-org/whisper-vad/blob/main/ggml-silero-v6.2.0.bin). See Licenses/Silero-LICENSE.txt.

## In-app updates

The Mac app includes [Sparkle 2.11.1](https://github.com/sparkle-project/Sparkle/releases/tag/2.11.1). See Licenses/Sparkle.txt for its copyright notices and license terms, including those of its dependencies.

Windows uses the system curl client and the Rust libraries ed25519-dalek, sha2 and zip to download, verify and unpack updates. See Licenses/Crates.txt for their versions and licenses.

## Rust and artwork

The app bundle includes Licenses/Crates.txt with the dependency list, notices and font licenses, and Licenses/Rust-library.html with the Rust standard library notices. On Windows, [Noto Sans CJK](https://github.com/notofonts/noto-cjk/tree/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans) provides fallback glyphs in the editor and exported subtitles. See Licenses/NotoSansCJK-LICENSE.txt for the SIL Open Font License 1.1. The icon font is from [Phosphor](https://phosphoricons.com/). The sample uses synthetic images, music and ambience described in [assets/README.md](https://github.com/perrness/fjordcut/blob/v0.1.6/assets/README.md). No camera manufacturer's LUT or hosted agent is included.
