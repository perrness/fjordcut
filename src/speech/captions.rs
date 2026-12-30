//! Convert Whisper's window-relative timestamps into editable timeline text.
use crate::{
    language::tr,
    model::{Aspect, Id, Ms, Project, TitleStyle},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Debug, Deserialize)]
pub(super) struct Segment {
    offsets: Offsets,
    text: String,
}

#[derive(Debug, Deserialize)]
struct Offsets {
    from: Ms,
    to: Ms,
}

#[derive(Debug, Serialize)]
pub(crate) struct Cue {
    pub start_ms: Ms,
    pub end_ms: Ms,
    pub text: String,
}

pub(super) fn columns(aspect: Aspect) -> usize {
    match aspect {
        Aspect::Landscape => 40,
        Aspect::Square => 32,
        Aspect::Portrait => 24,
    }
}

// Whisper's word-based limit is soft, especially in scripts without spaces.
// Balance long segments into cues, then each cue into at most two lines.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let chars: Vec<_> = text.chars().collect();
    let mut rest = chars.as_slice();
    let mut cues = vec![];
    let limit = 2 * width;
    while !rest.is_empty() {
        let mut size = rest.len();
        if size > limit {
            let target = size.div_ceil(size.div_ceil(limit));
            size = (width..=limit.min(size - width / 2))
                .filter(|&i| rest[i] == ' ')
                .min_by_key(|i| i.abs_diff(target))
                .unwrap_or(target);
        }
        let (chunk, tail) = rest.split_at(size);
        let mut text = String::new();
        if size > width {
            let at = (size - width..=width)
                .filter(|&i| chunk[i] == ' ')
                .min_by_key(|i| i.abs_diff(size / 2))
                .unwrap_or(size / 2);
            text.extend(&chunk[..at]);
            text.push('\n');
            text.extend(&chunk[at + usize::from(chunk[at] == ' ')..]);
        } else {
            text.extend(chunk);
        }
        cues.push(text);
        rest = tail.strip_prefix(&[' ']).unwrap_or(tail);
    }
    cues
}

/// Use the last seconds as look-ahead. If a line crosses the boundary, keep
/// it whole and resume the next window at its end instead of splitting a word.
pub(super) fn append(
    cues: &mut Vec<Cue>,
    segments: Vec<Segment>,
    window: Range<Ms>,
    until: Ms,
    aspect: Aspect,
) -> Ms {
    let mut cursor = window.start;
    for segment in segments {
        let Offsets { from, to } = segment.offsets;
        let length = window.end - window.start;
        let start_ms = (window.start + from.clamp(0, length)).max(cursor);
        let end_ms = window.start + to.clamp(0, length);
        if start_ms >= until || end_ms <= start_ms {
            continue;
        }
        let text = segment
            .text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !text.chars().any(char::is_alphanumeric)
            || (text.starts_with('[') && text.ends_with(']'))
        {
            continue;
        }
        let parts = wrap(&text, columns(aspect));
        let count = parts.len() as Ms;
        let duration = end_ms - start_ms;
        // Preserve both timestamps. A clipped last millisecond must never
        // create an empty layer or extend past the selected interval.
        let boundary = |i: Ms| start_ms + (duration * i + count - 1) / count;
        for (i, text) in parts.into_iter().enumerate() {
            let start_ms = boundary(i as Ms);
            let end_ms = boundary(i as Ms + 1);
            if start_ms < end_ms {
                cues.push(Cue {
                    start_ms,
                    end_ms,
                    text,
                });
            }
        }
        cursor = end_ms;
    }
    cursor.max(until)
}

pub(crate) fn existing(p: &Project, range: &Range<Ms>) -> usize {
    p.overlays
        .iter()
        .filter(|o| o.subtitle && o.at_ms < range.end && o.at_ms + o.duration_ms > range.start)
        .count()
}

/// Only replace subtitles whose visible span is in the analyzed interval.
/// Empty recognition never erases corrections.
pub(super) fn add(
    p: &mut Project,
    cues: &[Cue],
    range: &Range<Ms>,
    replace: bool,
) -> Result<Option<Id>> {
    if cues.is_empty() {
        return Ok(None);
    }
    if existing(p, range) > 0 {
        ensure!(
            replace,
            tr(
                "Det finnes allerede undertekster i tidsrommet.",
                "Subtitles already exist in this range. Use replace_existing only if requested."
            )
        );
        // Ripple trims leave text layers at their absolute times. When the
        // selection reaches the movie end, a hidden tail can't be selected.
        let through_end = range.end == p.duration();
        ensure!(
            p.overlays.iter().filter(|o| o.subtitle).all(|o| {
                let end = o.at_ms + o.duration_ms;
                end <= range.start
                    || o.at_ms >= range.end
                    || (o.at_ms >= range.start && (end <= range.end || through_end))
            }),
            tr(
                "Utvid tidsrommet slik at det dekker hele undertekster.",
                "Expand the range to include the entire existing subtitle."
            )
        );
        for o in p
            .overlays
            .iter()
            .filter(|o| o.subtitle && range.contains(&o.at_ms))
        {
            p.check_unlocked(o.id)?;
        }
        p.overlays
            .retain(|o| !o.subtitle || !range.contains(&o.at_ms));
    }
    let mut first = None;
    for cue in cues {
        let id = p.add_overlay(
            None,
            Some(cue.text.clone()),
            cue.start_ms,
            cue.end_ms - cue.start_ms,
        );
        let layer = p.overlays.last_mut().unwrap();
        layer.subtitle = true;
        layer.style = TitleStyle::Label;
        layer.width = 0.86;
        layer.y = 0.86;
        first.get_or_insert(id);
    }
    p.validate()?;
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(from: Ms, to: Ms, text: &str) -> Segment {
        Segment {
            offsets: Offsets { from, to },
            text: text.into(),
        }
    }

    #[test]
    fn window_keeps_a_crossing_line_once_and_restores_absolute_time() {
        let mut cues = vec![];
        let resume = append(
            &mut cues,
            vec![
                line(-10, 0, "out"),
                line(120, 340, " [BLANK_AUDIO] "),
                line(180, 220, " ♪ "),
                line(1200, 2600, "  Hei,\tBjørn!  "),
                line(2580, 4100, "Skal vi ta båten?"),
                line(4500, 5100, "I look-ahead"),
            ],
            4000..10000,
            7000,
            Aspect::Landscape,
        );
        assert_eq!(resume, 8100);
        append(
            &mut cues,
            vec![line(400, 2200, "Ja!")],
            resume..10000,
            10000,
            Aspect::Landscape,
        );
        let result: Vec<_> = cues
            .iter()
            .map(|c| (c.start_ms, c.end_ms, c.text.as_str()))
            .collect();
        assert_eq!(
            result,
            [
                (5200, 6600, "Hei, Bjørn!"),
                (6600, 8100, "Skal vi ta båten?"),
                (8500, 10000, "Ja!"),
            ]
        );
    }

    #[test]
    fn text_wraps_at_word_boundaries_and_keeps_unicode() {
        assert_eq!(
            wrap("Det står en båt på sjøen", 15),
            ["Det står en\nbåt på sjøen"]
        );
        assert_eq!(wrap("ÅåØøÆæ", 4), ["ÅåØ\nøÆæ"]);
        assert_eq!(wrap("Ja!", 10), ["Ja!"]);
    }

    #[test]
    fn long_unbroken_speech_is_split_without_losing_the_draft() {
        for aspect in [Aspect::Landscape, Aspect::Square, Aspect::Portrait] {
            let mut cues = vec![];
            let text = "海".repeat(128);
            append(
                &mut cues,
                vec![line(0, 1000, "God tur!"), line(1200, 9600, &text)],
                100..10_100,
                10_100,
                aspect,
            );
            assert_eq!(cues[0].text, "God tur!");
            let split = &cues[1..];
            assert!(split.len() >= 2);
            assert_eq!(split[0].start_ms, 1300);
            assert_eq!(split.last().unwrap().end_ms, 9700);
            assert!(
                split
                    .windows(2)
                    .all(|pair| pair[0].end_ms == pair[1].start_ms)
            );
            assert!(split.iter().all(|c| c.start_ms < c.end_ms
                && c.text.chars().count() <= 128
                && c.text.lines().count() <= 2
                && c.text.lines().all(|s| s.chars().count() <= columns(aspect))));
            assert_eq!(
                split
                    .iter()
                    .flat_map(|c| c.text.lines())
                    .collect::<String>(),
                text
            );
        }
    }

    #[test]
    fn replacing_through_a_shortened_movie_end_keeps_later_captions() -> Result<()> {
        use crate::model::{Kind, Media};
        let mut p = Project::new("Shorter cut");
        let id = p.import(Media {
            id: 0,
            path: std::env::temp_dir().join("take.mov"),
            kind: Kind::Video,
            duration_ms: 10_000,
            width: 640,
            height: 360,
            fps: 25.,
            has_audio: true,
            music: false,
            freetouse: None,
            prepared: false,
            sample: None,
        });
        p.append(id, 0, None)?;
        let line = |start_ms, end_ms| Cue {
            start_ms,
            end_ms,
            text: "Hei!".into(),
        };
        add(
            &mut p,
            &[line(8000, 9600), line(9600, 10_000)],
            &(0..10_000),
            false,
        )?;
        p.trim_video_at(9000, false)?;
        assert_eq!(p.duration(), 9000);
        let after_end = p.overlays[1].clone();
        let replacement = [line(8100, 8900)];
        assert!(add(&mut p, &replacement, &(0..9000), false).is_err());
        assert!(add(&mut p, &replacement, &(8100..9000), true).is_err());
        add(&mut p, &replacement, &(0..9000), true)?;
        assert_eq!(p.overlays.len(), 2);
        assert_eq!(p.overlays[0], after_end);
        assert_eq!(p.overlays[1].at_ms, 8100);
        Ok(())
    }

    #[test]
    fn replacement_respects_corrections_titles_and_adjacent_subtitles() -> Result<()> {
        let mut p = Project::new("Test");
        p.add_overlay(None, Some("Manual title".into()), 100, 5000);
        let cue = |start_ms, end_ms, text: &str| Cue {
            start_ms,
            end_ms,
            text: text.into(),
        };
        add(
            &mut p,
            &[cue(0, 1200, "One"), cue(1200, 4500, "Two")],
            &(0..4500),
            false,
        )?;
        p.overlays[1].text = Some("Correction".into());
        let original = p.clone();
        let new = [cue(50, 1000, "New words")];
        assert!(add(&mut p, &new, &(0..1200), false).is_err());
        assert!(add(&mut p, &new, &(0..1150), true).is_err());
        assert_eq!(add(&mut p, &[], &(0..4500), true)?, None);
        assert_eq!(p, original);
        let row = p.overlays[1].layer_id;
        p.lock_layer(row, true)?;
        assert!(add(&mut p, &new, &(0..1200), true).is_err());
        p.lock_layer(row, false)?;
        assert_eq!(p, original);
        let id = add(&mut p, &new, &(0..1200), true)?;
        assert_eq!(p.overlays.len(), 3);
        assert_eq!(p.overlays[0], original.overlays[0]);
        assert_eq!(p.overlays[1], original.overlays[2]);
        let o = &p.overlays[2];
        assert_eq!(Some(o.id), id);
        assert_eq!(
            (o.text.as_deref(), o.at_ms, o.duration_ms),
            (Some("New words"), 50, 950)
        );
        assert!(o.subtitle && o.style == TitleStyle::Label);
        Ok(())
    }
}
