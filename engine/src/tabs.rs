//! Which shown window each hidden window is a background tab of.
//!
//! macOS makes each native tab (Finder, Terminal, Ghostty) a window, but
//! nothing names a window's tab group, and many apps list only the shown tab
//! to Accessibility. A tab sent to the background keeps the frame of the tab
//! that took its place, so it is matched by frame, then stays with that tab,
//! or with whichever tab hides it in turn, while it is hidden.

use std::collections::HashMap;

use crate::backend::WindowId;
use crate::geometry::Rect;

/// A standard window that is neither on screen nor minimized.
pub struct Hidden {
    pub id: WindowId,
    pub pid: i32,
    /// Its last frame, which goes stale while it is hidden.
    pub frame: Rect,
    /// The shown tab it was behind at the last read, if any.
    pub host: Option<WindowId>,
    /// Whether a frame alone may make it a tab. Not during a Space change,
    /// when a window on another Space can sit at a shown window's frame.
    pub by_frame: bool,
}

/// Maps each hidden window that is a background tab to the shown window,
/// one of `shown` (id, pid, frame), whose place it takes.
pub fn hosts(shown: &[(WindowId, i32, Rect)], hidden: &[Hidden]) -> HashMap<WindowId, WindowId> {
    let is_shown = |id| shown.iter().any(|&(s, ..)| s == id);
    let by_frame = |h: &Hidden| {
        let found = shown.iter().find(|&&(_, pid, frame)| h.by_frame && pid == h.pid && frame == h.frame);
        found.map(|&(id, ..)| id)
    };
    let mut hosts: HashMap<WindowId, WindowId> = hidden
        .iter()
        .filter_map(|h| match h.host {
            Some(host) => is_shown(host).then_some((h.id, host)),
            None => Some((h.id, by_frame(h)?)),
        })
        .collect();
    // Behind a tab that went to the background itself: behind the one now shown.
    loop {
        let next: Vec<(WindowId, WindowId)> = hidden
            .iter()
            .filter(|h| !hosts.contains_key(&h.id))
            .filter_map(|h| Some((h.id, *hosts.get(&h.host?)?)))
            .collect();
        if next.is_empty() {
            break;
        }
        hosts.extend(next);
    }
    // Behind a tab that closed: the frame is all there is.
    for h in hidden {
        if let (false, Some(host)) = (hosts.contains_key(&h.id), by_frame(h)) {
            hosts.insert(h.id, host);
        }
    }
    hosts
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);
    const G: Rect = Rect::new(100.0, 0.0, 800.0, 600.0);

    fn hidden(id: WindowId, frame: Rect, host: Option<WindowId>) -> Hidden {
        Hidden { id, pid: 1, frame, host, by_frame: true }
    }

    #[test]
    fn a_window_hidden_at_a_shown_frame_of_its_app_is_its_tab() {
        let shown = [(2, 1, F), (3, 9, G)];
        assert_eq!(hosts(&shown, &[hidden(1, F, None)]), HashMap::from([(1, 2)]));
        assert!(hosts(&shown, &[hidden(1, G, None)]).is_empty(), "another app's window");
        let away = Hidden { by_frame: false, ..hidden(1, F, None) };
        assert!(hosts(&shown, &[away]).is_empty(), "during a Space change");
    }

    #[test]
    fn a_tab_stays_with_its_shown_tab_once_its_frame_is_stale() {
        assert_eq!(hosts(&[(2, 1, F)], &[hidden(1, G, Some(2))]), HashMap::from([(1, 2)]));
    }

    #[test]
    fn tabs_follow_their_shown_tab_into_the_background() {
        // 1 was shown with 2 behind it; 3 is the tab now shown.
        let hosts = hosts(&[(3, 1, F)], &[hidden(2, G, Some(1)), hidden(1, F, None)]);
        assert_eq!(hosts, HashMap::from([(1, 3), (2, 3)]));
    }

    #[test]
    fn a_tab_whose_shown_tab_closed_is_matched_by_frame() {
        assert_eq!(hosts(&[(3, 1, F)], &[hidden(2, F, Some(1))]), HashMap::from([(2, 3)]));
        assert!(hosts(&[(3, 1, F)], &[hidden(2, G, Some(1))]).is_empty());
    }
}
