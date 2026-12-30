//! Forward shuttle uses the native player. Reverse seeks are coalesced and
//! silent, including on compositions that do not support a negative rate.
use super::Editor;
use crate::{
    language::{tr, translated},
    model::Ms,
};
use std::time::Instant;

#[derive(Default)]
pub(super) struct Transport {
    pub rate: i8,
    rewind: Option<(Instant, Ms)>,
    pub range: Option<(Ms, Ms, bool)>,
}

impl Editor {
    fn can_play_scene(&mut self) -> bool {
        if self.shown || self.loading {
            return true;
        }
        self.pause();
        if let Some(error) = self.preview_error.clone() {
            self.error(error);
        }
        false
    }

    // A file can be replaced while the prepared scene is paused. Check
    // the part about to play before telling either native player to start.
    pub(super) fn can_play_audio(&mut self, until: Ms) -> bool {
        if !self.can_play_scene() {
            return false;
        }
        if let Err(error) = self.p.check_music(self.head..until) {
            self.pause();
            self.error(error);
            return false;
        }
        true
    }

    pub(super) fn playback_end(&self) -> Ms {
        self.transport
            .range
            .map(|(_, end, _)| end)
            .or_else(|| self.music.as_ref().map(|panel| panel.until))
            .unwrap_or_else(|| self.p.duration())
    }

    pub(super) fn shuttle(&mut self, forward: bool) {
        let end = self.p.duration();
        if end == 0 {
            return;
        }
        self.close_music(false);
        let previous = self.transport.rate;
        let direction = if forward { 1 } else { -1 };
        let speed = if previous.signum() == direction {
            (previous.abs() * 2).min(4)
        } else {
            1
        };
        if forward {
            self.pause();
            if self.head >= end - 5 {
                self.seek(0, true);
            }
            if !self.can_play_audio(end) {
                return;
            }
            self.playing = true;
            if self.shown {
                self.player.rate(speed);
            }
        } else {
            self.pause();
            if !self.can_play_scene() {
                return;
            }
            self.playing = true;
            if self.head <= 0 {
                self.head = end;
            }
            self.transport.rewind = Some((Instant::now(), self.head));
        }
        self.transport.rate = speed * direction;
        self.notify(if forward {
            translated!("Fremover {speed}×", "Forward {speed}×")
        } else {
            translated!(
                "Bakover {speed}×  ·  uten lyd",
                "Reverse {speed}×  ·  muted"
            )
        });
    }

    pub(super) fn play_range(&mut self, repeat: bool) {
        let end = self.p.duration();
        if end == 0 {
            return;
        }
        self.close_music(false);
        let (a, b) = match self.review.range {
            [Some(a), Some(b)] if a < b && b <= end => (a, b),
            _ => {
                let Some((at, c)) = self.p.clip_at(self.head.min(end - 1)) else {
                    return;
                };
                (at, at + c.duration())
            }
        };
        self.seek(a, true);
        if !self.can_play_audio(b) {
            return;
        }
        self.rail.follow = true;
        self.playing = true;
        self.transport.range = Some((a, b, repeat));
        if self.shown {
            self.player.play_until(b);
        }
        self.notify(if repeat {
            tr(
                "Gjenta utvalget   ·   K for å stoppe",
                "Loop selection   ·   K to stop",
            )
        } else {
            tr("Spill utvalget", "Play selection")
        });
    }

    pub(super) fn advance(&mut self) {
        let end = self.p.duration();
        if let Some((since, origin)) = self.transport.rewind {
            let at =
                origin - (since.elapsed().as_millis() as Ms) * Ms::from(self.transport.rate.abs());
            self.head = at.clamp(0, end);
            if self.head == 0 {
                self.seek(0, true);
            } else {
                self.player.rewind(self.head.min((end - 1).max(0)));
            }
            return;
        }
        self.head = self.player.position().clamp(0, end);
        if let Some((a, b, repeat)) = self.transport.range
            && (self.head >= b - 1 || b > end)
        {
            if repeat && b <= end {
                self.head = a;
                if !self.can_play_audio(b) {
                    return;
                }
                self.player.seek(a, true);
                self.player.play_until(b);
            } else {
                self.seek(b, true);
            }
        } else if self
            .music
            .as_ref()
            .is_some_and(|m| self.head >= m.until - 1)
            || self.head >= end - 1
        {
            self.pause();
        }
    }
}
