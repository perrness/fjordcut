#![cfg_attr(windows, windows_subsystem = "windows")]

use anyhow::{Context, Result, bail};
use std::{env, io, path::Path};

use fjordcut::{
    mcp::Server,
    media,
    model::{Codec, Quality, Resolution},
    store::Store,
};

const USAGE: &str = "Fjordcut — local video editor

  fjordcut [project.fjord]
  fjordcut mcp --root DIRECTORY
  fjordcut mcp --desktop
  fjordcut example DIRECTORY
  fjordcut inspect PROJECT.fjord
  fjordcut export PROJECT.fjord OUTPUT [480|720|1080|1440|2160] [CODEC] [compact|balanced|high|youtube]

  YouTube requires H.264 MP4. Default resolution is 1080p. Codec defaults to the first match for OUTPUT.
  MP4/MOV/MKV: h264, hevc10    MOV: prores422, prores_hq
  WebM/MKV: vp9               MP4/WebM/MKV: av1
  AVI: mpeg4                  GIF: gif
  Audio only: wav, flac, mp3, aac (.m4a)";

fn main() -> Result<()> {
    fjordcut::language::set_english(true);
    let args: Vec<_> = env::args()
        .skip(1)
        .filter(|s| !s.starts_with("-psn_"))
        .collect();
    match args.first().map(String::as_str) {
        Some("mcp") if args.len() == 2 && args[1] == "--desktop" => {
            Server::for_desktop().run(io::BufReader::new(io::stdin()), io::stdout().lock())
        }
        Some("mcp") => {
            if args.len() != 3 || args[1] != "--root" {
                bail!("{USAGE}");
            }
            Server::new(Path::new(&args[2]))?
                .run(io::BufReader::new(io::stdin()), io::stdout().lock())
        }
        Some("example") if args.len() == 2 => {
            println!(
                "{}",
                fjordcut::example::create(Path::new(&args[1]))?.display()
            );
            Ok(())
        }
        Some("inspect") if args.len() == 2 => {
            let snap = Store::new(Path::new(&args[1]))?.load()?;
            println!("{}", serde_json::to_string_pretty(&snap)?);
            Ok(())
        }
        Some("export") if (3..=6).contains(&args.len()) => {
            let snap = Store::new(Path::new(&args[1]))?.load()?;
            let resolution = match args.get(3).map(String::as_str) {
                Some("480") => Resolution::Sd,
                Some("1440") => Resolution::Qhd,
                Some("720") => Resolution::Hd,
                Some("2160") => Resolution::Uhd,
                Some("1080") | None => Resolution::FullHd,
                _ => bail!("{USAGE}"),
            };
            let ext = media::extension(Path::new(&args[2]));
            let codec = if let Some(name) = args.get(4) {
                serde_json::from_value(serde_json::json!(name)).context(USAGE)?
            } else {
                Codec::ALL
                    .into_iter()
                    .find(|c| c.extensions().contains(&ext.as_str()))
                    .context(USAGE)?
            };
            let quality: Quality = if let Some(name) = args.get(5) {
                serde_json::from_value(serde_json::json!(name)).context(USAGE)?
            } else {
                Quality::default()
            };
            snap.project.check_export_music(codec)?;
            let result = media::export_with_quality(
                &snap.project,
                resolution,
                codec,
                quality,
                Path::new(&args[2]),
                &media::Progress::default(),
            )
            .context("Export failed")?;
            if let Some(credits) = snap.project.music_credits(codec) {
                eprintln!(
                    "Remember to include these music credits in the post description before publishing.\n{credits}"
                );
            }
            println!("{}", serde_json::to_string_pretty(&result)?);
            Ok(())
        }
        Some("--version") => {
            println!("Fjordcut {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help" | "-h") => {
            println!("{USAGE}");
            Ok(())
        }
        _ if args.len() <= 1 => {
            let result = fjordcut::ui::run(args.first().map(Into::into));
            #[cfg(windows)]
            if let Err(error) = &result {
                // Explorer starts a GUI executable without a console. Keep
                // command-line and MCP failures exclusively on stderr.
                use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
                let message: Vec<u16> = format!("{error:#}").encode_utf16().chain([0]).collect();
                let title: Vec<u16> = "Fjordcut".encode_utf16().chain([0]).collect();
                // Both buffers are terminated and live through the modal call.
                unsafe {
                    MessageBoxW(
                        std::ptr::null_mut(),
                        message.as_ptr(),
                        title.as_ptr(),
                        MB_ICONERROR,
                    );
                }
            }
            result
        }
        _ => bail!("{USAGE}"),
    }
}
