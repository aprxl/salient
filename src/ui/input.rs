//! Deciding what the mouse means: a click on a control, a click on the map, a
//! drag of the map or of a slider. Nothing clicks or drags through a panel.

use super::{
    Action,
    canvas::{Canvas, Hit, Rect},
};

/// How far a press may wander and still be a click.
const SLOP: f32 = 5.;

#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    Click(Action),
    /// A control that cannot be used was clicked.
    Refused(String),
    MapClick([f32; 2]),
    MapDrag {
        from: [f32; 2],
        to: [f32; 2],
    },
    /// One of our units is being dragged.
    Carry(u32),
    /// And put down.
    Drop(u32, [f32; 2]),
    /// A slider held at `at` within `track`.
    Slide {
        action: Action,
        track: Rect,
        at: [f32; 2],
    },
}

enum Held {
    /// A button, identified by where it is.
    Control(Action, Rect),
    Slider(Action, Rect),
    /// Paper, wood or brass with nothing to press.
    Panel,
    Map,
    /// The map, with one of our units under the press.
    Piece(u32),
}

struct Press {
    held: Held,
    origin: [f32; 2],
    last: [f32; 2],
    dragged: bool,
}

#[derive(Default)]
pub struct Router {
    press: Option<Press>,
}

/// The clickable places of the frame last shown.
pub struct Surface<'a> {
    pub hits: &'a [Hit],
    pub blockers: &'a [Rect],
    /// Whether the map takes input behind the interface.
    pub map: bool,
}

fn slides(action: Action) -> bool {
    matches!(action, Action::Lever | Action::Chart | Action::Scrub)
}

impl Surface<'_> {
    /// Whether the point lies on the interface rather than the map.
    pub fn covered(&self, p: [f32; 2]) -> bool {
        !self.map
            || self.blockers.iter().any(|b| b.contains(p))
            || self.hits.iter().any(|h| h.rect.contains(p))
    }
}

impl Router {
    pub fn cancel(&mut self) {
        self.press = None;
    }

    /// The press on the map was on one of our units, so a drag carries it
    /// and leaves the map where it is.
    pub fn grab(&mut self, unit: u32) {
        if let Some(press) = &mut self.press
            && matches!(press.held, Held::Map)
        {
            press.held = Held::Piece(unit);
        }
    }

    pub fn press(&mut self, at: [f32; 2], surface: &Surface) -> Option<Gesture> {
        let mut gesture = None;
        let held = match Canvas::hit_at(surface.hits, at) {
            Some(h) if slides(h.action) => {
                gesture = Some(Gesture::Slide {
                    action: h.action,
                    track: h.rect,
                    at,
                });
                Held::Slider(h.action, h.rect)
            }
            Some(h) => Held::Control(h.action, h.rect),
            None if surface.covered(at) => Held::Panel,
            None => Held::Map,
        };
        self.press = Some(Press {
            held,
            origin: at,
            last: at,
            dragged: false,
        });
        gesture
    }

    pub fn motion(&mut self, at: [f32; 2]) -> Option<Gesture> {
        let press = self.press.as_mut()?;
        // The first step of a drag starts from where the ground was grabbed.
        let from = if press.dragged {
            press.last
        } else {
            press.origin
        };
        press.last = at;
        press.dragged |= (at[0] - press.origin[0]).hypot(at[1] - press.origin[1]) > SLOP;
        match press.held {
            Held::Slider(action, track) => Some(Gesture::Slide { action, track, at }),
            Held::Map if press.dragged => Some(Gesture::MapDrag { from, to: at }),
            Held::Piece(unit) if press.dragged => Some(Gesture::Carry(unit)),
            _ => None,
        }
    }

    pub fn release(&mut self, at: [f32; 2], surface: &Surface) -> Option<Gesture> {
        let press = self.press.take()?;
        match press.held {
            Held::Control(action, rect) => {
                // Still there, and still under the pointer.
                let hit = Canvas::hit_at(surface.hits, at)?;
                (hit.action == action && rect.contains(at)).then(|| match &hit.refused {
                    Some(why) => Gesture::Refused(why.clone()),
                    None => Gesture::Click(action),
                })
            }
            Held::Map | Held::Piece(_) if !press.dragged => Some(Gesture::MapClick(at)),
            Held::Piece(unit) => Some(Gesture::Drop(unit, at)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(rect: Rect, action: Action, refused: Option<&str>) -> Hit {
        Hit {
            rect,
            action,
            refused: refused.map(Into::into),
        }
    }

    fn setup() -> (Vec<Hit>, Vec<Rect>) {
        let panel = Rect::new(0., 0., 200., 100.);
        (
            vec![
                hit(Rect::new(10., 10., 50., 20.), Action::Menu, None),
                hit(Rect::new(70., 10., 50., 20.), Action::Quit, Some("no")),
                hit(Rect::new(10., 50., 20., 40.), Action::Lever, None),
            ],
            vec![panel],
        )
    }

    fn run(path: &[[f32; 2]]) -> Vec<Gesture> {
        let (hits, blockers) = setup();
        let surface = Surface {
            hits: &hits,
            blockers: &blockers,
            map: true,
        };
        let mut router = Router::default();
        let mut out: Vec<Gesture> = router.press(path[0], &surface).into_iter().collect();
        for &p in &path[1..] {
            out.extend(router.motion(p));
        }
        out.extend(router.release(path[path.len() - 1], &surface));
        out
    }

    #[test]
    fn a_button_clicks_only_when_released_on_it() {
        assert_eq!(run(&[[20., 20.]]), [Gesture::Click(Action::Menu)]);
        assert_eq!(run(&[[20., 20.], [300., 300.]]), []);
        assert_eq!(run(&[[80., 20.]]), [Gesture::Refused("no".into())]);
    }

    #[test]
    fn nothing_passes_through_a_panel() {
        // A drag from bare paper moves nothing and clicks nothing.
        assert_eq!(run(&[[150., 50.], [400., 300.]]), []);
        assert_eq!(run(&[[150., 50.]]), []);
        // Releasing on a panel after dragging the map is not a click.
        let dragged = run(&[[300., 300.], [150., 50.]]);
        assert!(matches!(dragged[..], [Gesture::MapDrag { .. }]));
    }

    #[test]
    fn a_still_press_on_the_map_selects_and_a_drag_pans() {
        assert_eq!(
            run(&[[300., 300.], [302., 301.]]),
            [Gesture::MapClick([302., 301.])]
        );
        let dragged = run(&[[300., 300.], [302., 300.], [330., 300.], [340., 310.]]);
        assert_eq!(
            dragged,
            [
                Gesture::MapDrag {
                    from: [300., 300.],
                    to: [330., 300.]
                },
                Gesture::MapDrag {
                    from: [330., 300.],
                    to: [340., 310.]
                },
            ]
        );
    }

    #[test]
    fn a_piece_dragged_is_carried_and_the_map_stays() {
        let (hits, blockers) = setup();
        let surface = Surface {
            hits: &hits,
            blockers: &blockers,
            map: true,
        };
        let mut router = Router::default();
        router.press([300., 300.], &surface);
        router.grab(7);
        assert_eq!(router.motion([330., 300.]), Some(Gesture::Carry(7)));
        assert_eq!(
            router.release([340., 300.], &surface),
            Some(Gesture::Drop(7, [340., 300.]))
        );
    }

    #[test]
    fn a_slider_follows_the_pointer_anywhere() {
        let out = run(&[[15., 60.], [500., 500.]]);
        assert_eq!(out.len(), 2);
        assert!(matches!(out[1], Gesture::Slide { at, .. } if at == [500., 500.]));
    }
}
