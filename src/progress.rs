//! Per-tab navigation feedback. WebView2 reports milestones, not byte counts.
use std::time::Instant;

#[derive(Default)]
pub struct Progress {
    navigation: Option<u64>,
    transition: Option<(Instant, f32, f32)>,
    pub ready: bool,
}

impl Progress {
    pub fn loading(&self) -> bool {
        self.navigation.is_some()
    }

    pub fn start(&mut self, id: u64) {
        if self.navigation != Some(id) {
            self.navigation = Some(id);
            self.ready = false;
            self.transition = Some((Instant::now(), 0.08, 0.08));
        }
    }
    pub fn content(&mut self, id: u64) {
        if self.navigation == Some(id) {
            self.advance(0.65);
        }
    }
    pub fn finish(&mut self, id: u64) -> bool {
        if self.navigation != Some(id) {
            return false;
        }
        self.advance(1.0);
        self.navigation = None;
        self.ready = true;
        true
    }
    fn advance(&mut self, target: f32) {
        let from = self.line(true).map_or(0.08, |(width, _)| width);
        self.transition = Some((Instant::now(), from, target));
    }
    pub fn animating(&self) -> bool {
        self.transition.is_some_and(|(start, from, to)| {
            from != to && start.elapsed().as_millis() < if self.ready { 500 } else { 200 }
        })
    }
    pub fn line(&self, motion: bool) -> Option<(f32, f32)> {
        let (start, from, to) = self.transition?;
        let elapsed = start.elapsed().as_secs_f32();
        let mix = if motion { (elapsed / 0.2).min(1.) } else { 1. };
        let opacity = if self.ready {
            if !motion {
                return None;
            }
            1. - ((elapsed - 0.2) / 0.3).clamp(0., 1.)
        } else {
            1.
        };
        (opacity > 0.).then_some((from + (to - from) * mix, opacity * 0.9))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacement_ignores_stale_callbacks_and_redirect_preserves_progress() {
        let mut p = Progress::default();
        p.start(4);
        p.start(5);
        p.content(4);
        assert_eq!(p.line(false).unwrap().0, 0.08);
        p.content(5);
        p.start(5);
        assert_eq!(p.line(false).unwrap().0, 0.65);
        assert!(!p.finish(4));
        assert!(p.finish(5));
        assert!(p.ready && p.line(false).is_none());
        assert!(!p.finish(5));
    }
}
