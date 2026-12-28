//! A self-contained, editable sample. The installer supplies the clips.
//! Each launch creates a new private folder for the user to keep or discard.
use crate::{color::Look, language::tr, media, model::*, store::Store};
use anyhow::{Context, Result};
use image::{
    Delay, Frame, Rgba, RgbaImage,
    codecs::gif::{GifEncoder, Repeat},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

const MEDIA: [&str; 7] = [
    "Sognefjorden.mp4",
    "Elva.mp4",
    "Naustet.mp4",
    "Fossen.mp4",
    "Utsikten.mp4",
    "Etterglod.mp3",
    "Fossefall.mp3",
];

fn resources() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    #[cfg(windows)]
    let base = exe.parent()?;
    #[cfg(not(windows))]
    let base = exe.parent()?.parent()?;
    [base.join("Resources/Example"), base.join("fjord-example")]
        .into_iter()
        .find(|dir| MEDIA.iter().all(|m| dir.join(m).is_file()))
}

pub fn available() -> bool {
    static INSTALLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *INSTALLED.get_or_init(|| resources().is_some())
}

fn marker(path: &Path) -> Result<()> {
    let mut enc = GifEncoder::new(fs::File::create_new(path)?);
    enc.set_repeat(Repeat::Infinite)?;
    for frame in 0..30 {
        let phase = frame as f32 / 30.;
        let image = RgbaImage::from_fn(144, 144, |x, y| {
            let d = (x as f32 - 71.5).hypot(y as f32 - 71.5);
            let ring = (d - 22. - phase * 46.).abs() < 3.5 * (1. - phase);
            if d < 9. {
                Rgba([83, 235, 207, 255])
            } else if d < 14. || ring {
                Rgba([255, 255, 255, 255])
            } else if d < 17. {
                Rgba([11, 36, 45, 255])
            } else {
                Rgba([0, 0, 0, 0])
            }
        });
        enc.encode_frame(Frame::from_parts(
            image,
            0,
            0,
            Delay::from_numer_denom_ms(40, 1),
        ))?;
    }
    Ok(())
}

pub fn create(parent: &Path) -> Result<PathBuf> {
    let resources = resources().context(tr(
        "Eksempelmediene mangler. Kjør scripts/build-example.sh.",
        "Missing sample media. Run scripts/build-example.sh.",
    ))?;
    let folder = tempfile::Builder::new()
        .prefix("Vestlandet-")
        .rand_bytes(6)
        .tempdir_in(crate::files::canonical(parent)?)?;
    let mut p = Project::new("Vestlandet");
    p.fps_milli = 25000;
    let mut sources = Vec::new();
    for name in MEDIA {
        let path = folder.path().join(name);
        fs::copy(resources.join(name), &path)?;
        sources.push(p.import(media::probe(&path)?));
    }
    let path = folder.path().join("Puls.gif");
    marker(&path)?;
    let pin = p.import(media::probe(&path)?);
    let mut warm = Look::Travel.grade();
    warm.wheels.lift.set_color("#23646B", 0.19)?;
    warm.wheels.gain.set_color("#F8C47E", 0.18)?;
    warm.curves.red.insert(0.58, 0.60);
    p.save_preset("Siste sollys", warm)?;
    let mut mist = Look::Nordic.grade();
    mist.wheels.lift.set_color("#0D5257", 0.14)?;
    p.save_preset("Morgendis", mist)?;
    let grades = [
        warm,
        Look::Travel.grade(),
        Look::Neutral.grade(),
        mist,
        warm,
    ];
    for (i, ms) in [3040, 1720, 1560, 2560, 3120].into_iter().enumerate() {
        p.append(sources[i], 400, Some(400 + ms))?;
        p.clips[i].grade = grades[i];
    }
    p.clips[4].fade_out_ms = 520;
    p.classify(sources[5], true)?;
    p.add_sound(
        sources[5],
        0,
        0,
        Some(12000.min(p.media(sources[5])?.duration_ms)),
    )?;
    p.sounds[0].volume = 0.86;
    p.add_sound(sources[6], 5960, 0, None)?;
    p.sounds[1].volume = 0.8;
    p.sounds[1].fade_in_ms = 550;
    p.sounds[1].fade_out_ms = 1150;
    p.add_overlay(None, Some("Vestlandet".into()), 0, 2840);
    let title = &mut p.overlays[0];
    title.style = TitleStyle::Postcard;
    title.y = 0.72;
    title.width = 0.49;
    title.fade_in_ms = 200;
    title.fade_out_ms = 440;
    p.add_overlay(Some(pin), None, 3160, 1440);
    let pin = &mut p.overlays[1];
    pin.width = 0.1;
    pin.x = 0.52;
    pin.y = 0.48;
    pin.fade_in_ms = 120;
    pin.fade_out_ms = 160;
    let project = folder.path().join("Vestlandet.fjord");
    Store::new(&project)?.create(p)?;
    Ok(folder.keep().join("Vestlandet.fjord"))
}
