/// One-dimensional scroll geometry shared by the document and thumbnail list.
pub struct Scrollbar {
    pub start: f64,
    pub length: f64,
    travel: f64,
    max_scroll: f64,
}

impl Scrollbar {
    const INSET: f64 = 4.;

    pub fn new(viewport: f64, content: f64, scroll: f64) -> Option<Self> {
        let track = viewport - 2. * Self::INSET;
        let max_scroll = content - viewport;
        if max_scroll <= 0. || track <= 1. {
            return None;
        }
        let length = (track * viewport / content).max(30.).min(track - 1.);
        let travel = track - length;
        Some(Self {
            start: Self::INSET + travel * (scroll / max_scroll).clamp(0., 1.),
            length,
            travel,
            max_scroll,
        })
    }

    /// Grab the thumb where pressed, or center it on a click in the track.
    pub fn grab(&self, cursor: f64) -> f64 {
        if (self.start..=self.start + self.length).contains(&cursor) {
            cursor - self.start
        } else {
            self.length / 2.
        }
    }

    pub fn scroll_at(&self, cursor: f64, grab: f64) -> f64 {
        ((cursor - grab - Self::INSET) / self.travel).clamp(0., 1.) * self.max_scroll
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_when_all_rows_fit() {
        assert!(Scrollbar::new(687., 664., 0.).is_none());
        assert!(Scrollbar::new(664., 664., 0.).is_none());
    }

    #[test]
    fn grab_preserves_position_and_reaches_both_ends() {
        let bar = Scrollbar::new(687., 99600., 25000.).unwrap();
        let y = bar.start + 7.;
        let grab = bar.grab(y);
        assert!((bar.scroll_at(y, grab) - 25000.).abs() < 1e-8);
        assert_eq!(bar.scroll_at(-10., grab), 0.);
        assert_eq!(bar.scroll_at(687., grab), 98913.);
        let mid = 687. / 2.;
        assert_eq!(bar.scroll_at(mid, bar.grab(mid)), 98913. / 2.);
    }
}
