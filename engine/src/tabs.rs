//! Which shown window each hidden window is a background tab of.
//!
//! macOS makes each native tab (Finder, Terminal, Ghostty) a window, but
//! nothing names a window's tab group, and many apps list only the shown tab
//! to Accessibility. A tab sent to the background keeps the frame of the tab
//! that took its place, so it is matched by frame, then stays with that tab,
//! or whichever takes the front from it, while it is hidden.

use std::collections::HashMap;

use crate::backend::WindowId;
use crate::geometry::Rect;

/// A window on screen, or in fullscreen.
pub struct Shown {
    pub id: WindowId,
    pub pid: i32,
    pub frame: Rect,
    /// The shown tab it was behind at the last read, if it was a background tab.
    pub was_behind: Option<WindowId>,
    /// Not reported at the last read: opened, or a tab come to the front.
    pub came_forward: bool,
}

/// Which shown windows a frame alone may make a hidden window a tab of.
#[derive(Clone, Copy, PartialEq)]
pub enum ByFrame {
    /// None, as during a Space change, when a window on another Space can
    /// sit at a shown window's frame.
    Never,
    /// Windows coming forward, as a tab does when another goes back. Not
    /// those already shown, which may share a parked column's frame with a
    /// window on another Space.
    ComingForward,
    /// Any, for a background tab its app lists.
    Any,
}

/// A standard window that is neither on screen nor minimized.
pub struct Hidden {
    pub id: WindowId,
    pub pid: i32,
    /// Its last frame, which goes stale while it is hidden.
    pub frame: Rect,
    /// The shown tab it was behind at the last read, if any.
    pub host: Option<WindowId>,
    pub by_frame: ByFrame,
}

/// Maps each hidden window that is a background tab to the shown window
/// whose place it takes. `shown` comes in order of preference for a frame
/// several windows share.
pub fn hosts(shown: &[Shown], hidden: &[Hidden]) -> HashMap<WindowId, WindowId> {
    let by_frame = |h: &Hidden| {
        let allowed = |s: &Shown| match h.by_frame {
            ByFrame::Never => false,
            ByFrame::ComingForward => s.came_forward,
            ByFrame::Any => true,
        };
        let found = shown.iter().find(|s| allowed(s) && s.pid == h.pid && s.frame == h.frame);
        found.map(|s| s.id)
    };
    let mut hosts: HashMap<WindowId, WindowId> = hidden
        .iter()
        .filter_map(|h| match h.host {
            Some(host) => shown.iter().any(|s| s.id == host).then_some((h.id, host)),
            None => Some((h.id, by_frame(h)?)),
        })
        .collect();
    // Behind a tab that left the front: behind the one that took it, which
    // hid that tab or came forward from behind it.
    loop {
        let next: Vec<(WindowId, WindowId)> = hidden
            .iter()
            .filter(|h| !hosts.contains_key(&h.id))
            .filter_map(|h| {
                let old = h.host?;
                let new = hosts.get(&old).copied();
                Some((h.id, new.or_else(|| shown.iter().find(|s| s.was_behind == Some(old)).map(|s| s.id))?))
            })
            .collect();
        if next.is_empty() {
            break;
        }
        hosts.extend(next);
    }
    // Behind a tab that closed with no tab known to come forward from behind it.
    let by_frame_alone: Vec<(WindowId, WindowId)> =
        hidden.iter().filter(|h| !hosts.contains_key(&h.id)).filter_map(|h| Some((h.id, by_frame(h)?))).collect();
    hosts.extend(by_frame_alone);
    hosts
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);
    const G: Rect = Rect::new(100.0, 0.0, 800.0, 600.0);

    fn shown(id: WindowId, frame: Rect) -> Shown {
        Shown { id, pid: 1, frame, was_behind: None, came_forward: false }
    }

    fn hidden(id: WindowId, frame: Rect, host: Option<WindowId>) -> Hidden {
        Hidden { id, pid: 1, frame, host, by_frame: ByFrame::Any }
    }

    #[test]
    fn a_window_just_hidden_at_a_shown_frame_of_its_app_is_its_tab() {
        let other_app = Shown { pid: 9, ..shown(3, G) };
        let shown = [shown(2, F), other_app];
        assert_eq!(hosts(&shown, &[hidden(1, F, None)]), HashMap::from([(1, 2)]));
        assert!(hosts(&shown, &[hidden(1, G, None)]).is_empty(), "another app's window");
        let away = Hidden { by_frame: ByFrame::Never, ..hidden(1, F, None) };
        assert!(hosts(&shown, &[away]).is_empty(), "during a Space change");
    }

    #[test]
    fn an_unlisted_window_is_matched_by_frame_only_to_one_coming_forward() {
        let unlisted = || Hidden { by_frame: ByFrame::ComingForward, ..hidden(1, F, None) };
        assert!(hosts(&[shown(2, F)], &[unlisted()]).is_empty(), "already shown");
        let forward = Shown { came_forward: true, ..shown(2, F) };
        assert_eq!(hosts(&[forward], &[unlisted()]), HashMap::from([(1, 2)]));
    }

    #[test]
    fn the_first_shown_window_at_a_frame_wins() {
        assert_eq!(hosts(&[shown(3, F), shown(2, F)], &[hidden(1, F, None)]), HashMap::from([(1, 3)]));
    }

    #[test]
    fn a_tab_stays_with_its_shown_tab_whatever_its_frame() {
        let stale = Hidden { by_frame: ByFrame::Never, ..hidden(1, G, Some(2)) };
        assert_eq!(hosts(&[shown(2, F), shown(3, G)], &[stale]), HashMap::from([(1, 2)]));
    }

    #[test]
    fn tabs_follow_their_shown_tab_into_the_background() {
        // 1 was shown with 2 behind it, and 4 behind 2's host in turn; 3 is now shown.
        let behind = |id, host| Hidden { by_frame: ByFrame::Never, ..hidden(id, G, Some(host)) };
        let hosts = hosts(&[shown(3, F)], &[behind(4, 2), behind(2, 1), hidden(1, F, None)]);
        assert_eq!(hosts, HashMap::from([(1, 3), (2, 3), (4, 3)]));
    }

    #[test]
    fn tabs_follow_the_tab_that_came_forward_from_behind_their_closed_one() {
        let forward = Shown { was_behind: Some(1), ..shown(3, F) };
        let behind = Hidden { by_frame: ByFrame::Never, ..hidden(2, G, Some(1)) };
        assert_eq!(hosts(&[shown(5, G), forward], &[behind]), HashMap::from([(2, 3)]));
        let behind = Hidden { by_frame: ByFrame::Never, ..hidden(2, G, Some(1)) };
        assert!(hosts(&[shown(5, G), shown(3, F)], &[behind]).is_empty());
    }

    #[test]
    fn a_tab_whose_shown_tab_closed_falls_back_on_its_frame() {
        assert_eq!(hosts(&[shown(5, G), shown(3, F)], &[hidden(2, F, Some(1))]), HashMap::from([(2, 3)]));
    }
}
