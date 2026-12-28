use super::*;

pub(in crate::media) fn render(
    project: &Project,
    resolution: Resolution,
    codec: Codec,
    quality: Quality,
    output: &Path,
    progress: &Progress,
) -> Result<u64> {
    let audio_only = codec.audio_only();
    let scene = Scene::new(
        project,
        if audio_only { 180 } else { resolution.pixels() },
        audio_only,
    )?;
    let edit = &scene.0.edit;
    let audio = scene.has_audio() && codec != Codec::Gif;
    ensure!(
        !audio_only || audio,
        tr(
            "Filmen har ingen aktiv lyd",
            "The movie has no active audio"
        )
    );
    let mut cmd = formats::encoder()?;
    let deep = matches!(
        codec,
        Codec::Hevc10 | Codec::Prores422 | Codec::ProresHq | Codec::Av1
    );
    if !audio_only {
        cmd.args([
            "-f",
            "rawvideo",
            "-video_size",
            &format!("{}x{}", edit.width, edit.height),
            "-pix_fmt",
            if deep { "rgb48le" } else { "rgb24" },
            "-framerate",
            &format!("{}/{}", edit.fps_num, edit.fps_den),
            "-i",
            "pipe:0",
        ]);
    }
    // Keep a single seekable mix next to the temporary output. This avoids
    // writer deadlocks when the encoder requests audio ahead of video.
    let weight = if !audio {
        0
    } else if audio_only {
        700
    } else {
        100
    };
    if audio {
        let pcm = output.with_file_name("audio.pcm");
        let mut mix = Mixer::new(&scene, 0);
        mix.write(
            BufWriter::new(File::create_new(&pcm)?),
            edit.duration_ms,
            progress,
            weight,
        )?;
        cmd.args(["-f", "s16le", "-ar", "48000", "-ac", "2", "-i"])
            .arg(pcm);
    }
    formats::configure_output(&mut cmd, codec, quality, audio, output)?;
    if quality == Quality::Youtube {
        cmd.arg("-b:v").arg(
            quality
                .youtube_bitrate(resolution, project.fps_milli)
                .to_string(),
        );
    }
    if !audio_only && codec != Codec::Gif {
        cmd.args([
            "-vf",
            "scale=out_color_matrix=bt709:out_range=tv,setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-colorspace",
            "bt709",
        ]);
    }
    cmd.arg(output);
    let frames = formats::run(cmd, progress, |mut pipe| {
        if audio_only {
            return Ok(0);
        }
        let count = scene.count();
        let mut frames = Pictures::new(&scene, 0, deep);
        for i in 0..count {
            progress.check()?;
            pipe.write_all(frames.next()?)?;
            progress.permille.store(
                (weight + (990 - weight) * (i + 1) / count) as u32,
                Ordering::Relaxed,
            );
        }
        Ok(count as u64)
    })?;
    progress.check()?;
    let result = decoder::probe(output, false, Some(progress))?;
    if deep {
        let expected = match codec {
            Codec::Prores422 | Codec::ProresHq => "yuv422p10le",
            _ => "yuv420p10le",
        };
        ensure!(
            result["pix_fmt"] == expected,
            "The encoder did not produce 10-bit video"
        );
    }
    if !audio_only {
        ensure!(
            result["width"] == edit.width && result["height"] == edit.height,
            "Unexpected output size"
        );
        if codec != Codec::Gif {
            ensure!(
                result["duration_ms"]
                    .as_i64()
                    .is_some_and(|n| n.abs_diff(edit.duration_ms) <= 85),
                "Unexpected output duration"
            );
        }
    }
    ensure!(result["has_audio"] == audio, "Unexpected output audio");
    progress.check()?;
    Ok(frames)
}

pub(in crate::media) fn publish(output: &Path, dest: &Path) -> Result<()> {
    // On Windows tempfile uses MoveFileExW without REPLACE_EXISTING. A
    // second app creating the target during export always wins the race.
    tempfile::TempPath::try_from_path(output)?.persist_noclobber(dest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finishing_export_preserves_a_new_destination() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dest = temp.path().join("movie.mp4");
        let work = temp.path().join("temp.mp4");
        std::fs::write(&work, b"render")?;
        std::fs::write(&dest, b"existing")?;
        assert!(publish(&work, &dest).is_err());
        assert_eq!(std::fs::read(dest)?, b"existing");
        Ok(())
    }
}
