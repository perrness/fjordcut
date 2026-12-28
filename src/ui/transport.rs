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
            self.playing = true;
            self.player.rate(speed);
        } else {
            self.pause();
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
        self.rail.follow = true;
        self.playing = true;
        self.transport.range = Some((a, b, repeat));
        self.player.play(true);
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
                self.player.seek(a, true);
                self.player.play(true);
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
