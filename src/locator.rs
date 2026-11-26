//! Finding text on screen: the cheap, exact way first (the interface tree), then in pixels (OCR)
//! for apps that can't be read.

use crate::geometry::{Point, Screen};
use crate::platform::{AppRef, Platform};
use crate::policy::Policy;
use crate::ui;
use crate::util::{Result, fail, quoted};

pub struct Candidate<E> {
    pub summary: String,
    /// In global screen points.
    pub center: Point,
    pub exact: bool,
    /// Set when the interface tree found it, so it can be pressed without moving the mouse.
    pub element: Option<E>,
    /// The app it belongs to, when known, so a click can bring it forward if it's covered.
    pub pid: Option<i32>,
    pub pressable: bool,
}

pub fn find<P: Platform>(
    platform: &P,
    text: &str,
    app: Option<&AppRef>,
    policy: &Policy,
    screen: &Screen,
) -> Result<Vec<Candidate<P::Element>>> {
    let can_read = platform.can_control();
    let can_see = platform.can_screen();
    if !can_read && !can_see {
        return fail(format!(
            "Finding text needs permission to read the interface or the screen, and both are off for {}. \
             Run `observee doctor` for how to turn them on.",
            platform.host_app()
        ));
    }

    if can_read {
        let target = app.cloned().or_else(|| platform.frontmost_app());
        if let Some(target) = target.filter(|target| !policy.is_blocked_app(platform, target.pid, &target.name)) {
            let found: Vec<_> = ui::search(platform, text, &target, 5000)
                .into_iter()
                .map(|found| Candidate {
                    summary: found.node.summary(),
                    center: found.center,
                    exact: found.exact,
                    pressable: found.node.pressable,
                    element: Some(found.element),
                    pid: Some(target.pid),
                })
                .collect();
            if !found.is_empty() {
                return Ok(rank(found));
            }
        }
    }

    if !can_see {
        return Ok(Vec::new());
    }
    let blocked: Vec<_> = policy.blocked_windows(platform).into_iter().map(|window| window.bounds).collect();
    let frames = match app {
        Some(app) => match platform.windows().into_iter().find(|window| window.pid == app.pid) {
            Some(window) => vec![platform.capture_window(&window)?],
            None => return Ok(Vec::new()),
        },
        None => screen
            .displays
            .iter()
            .map(|display| platform.capture_screen(display.bounds).map(|frame| frame.redacting(&blocked)))
            .collect::<Result<Vec<_>>>()?,
    };
    let mut found = Vec::new();
    for frame in &frames {
        for text_match in platform.recognize_text(frame, Some(text))? {
            found.push(Candidate {
                summary: format!("text {}", quoted(&text_match.line, 80)),
                center: text_match.frame.center(),
                exact: crate::text::is_exact(text, &text_match.line),
                element: None,
                pid: None,
                pressable: false,
            });
        }
    }
    Ok(rank(found))
}

/// Whole-text matches first, then things that can be pressed, otherwise screen order.
pub fn rank<E>(candidates: Vec<Candidate<E>>) -> Vec<Candidate<E>> {
    let mut indexed: Vec<(usize, Candidate<E>)> = candidates.into_iter().enumerate().collect();
    indexed.sort_by_key(|(index, candidate)| (!candidate.exact, !candidate.pressable, *index));
    indexed.into_iter().map(|(_, candidate)| candidate).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fake::fixture;

    fn candidate(summary: &str, exact: bool, pressable: bool) -> Candidate<()> {
        Candidate { summary: summary.into(), center: Point::default(), exact, element: None, pid: None, pressable }
    }

    #[test]
    fn ranks_whole_matches_then_pressable_then_order() {
        let ranked = rank(vec![
            candidate("text", false, false),
            candidate("link", false, true),
            candidate("exact text", true, false),
            candidate("exact button", true, true),
        ]);
        let order: Vec<_> = ranked.iter().map(|c| c.summary.as_str()).collect();
        assert_eq!(order, vec!["exact button", "exact text", "link", "text"]);
    }

    #[test]
    fn finds_in_the_interface_tree_first() {
        let fake = fixture();
        let found = find(&fake, "Press me", None, &Policy::default(), &fake.screen()).unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].exact && found[0].element.is_some());
    }

    #[test]
    fn falls_back_to_ocr_with_tight_boxes() {
        let fake = fixture();
        let found = find(&fake, "sign in", None, &Policy::default(), &fake.screen()).unwrap();
        assert_eq!(
            found.iter().map(|c| c.summary.as_str()).collect::<Vec<_>>(),
            vec!["text \"Sign in\"", "text \"Sign in with Apple\""]
        );
        // "Sign in" is the first 7 of 18 characters of the second line, so its center is left of the line's.
        assert!(found[1].center.x < 480.0);
    }
}
