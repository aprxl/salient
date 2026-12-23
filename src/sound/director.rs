//! Joins the ambience model and the cues, once a frame, into messages for the
//! mixer. It holds no device, so the game can run without one.

use super::{
    Volumes,
    cues::{Cues, Listener, Places, Touch},
    mix::{self, Scene, Smoother},
    mixer::{Frame, Message},
};
use crate::game::PLAYER;
use salient_sim::{Event, NationId};

/// Messages kept when nobody is collecting them.
const KEPT: usize = 64;

/// The state of things, this frame.
pub struct Moment<'a> {
    /// Real seconds since the last.
    pub dt: f32,
    /// Times the game's ordinary pace; 0 when paused.
    pub speed: u32,
    /// The place under the camera, when there is one to hear.
    pub scene: Option<Scene>,
    pub listener: Listener,
    pub events: &'a [Event],
    /// Nations attacking us.
    pub invaders: &'a [NationId],
    pub places: Option<&'a dyn Places>,
    pub mirv_in_flight: bool,
    pub volumes: Volumes,
}

impl Moment<'_> {
    /// Nothing going on: no match, or nothing to hear of it.
    pub fn still(dt: f32, volumes: Volumes) -> Self {
        Self {
            dt,
            speed: 1,
            scene: None,
            listener: Listener::default(),
            events: &[],
            invaders: &[],
            places: None,
            mirv_in_flight: false,
            volumes,
        }
    }
}

pub struct Director {
    smoother: Smoother,
    cues: Cues,
    frame: Frame,
    out: Vec<Message>,
}

impl Default for Director {
    fn default() -> Self {
        Self {
            smoother: Smoother::default(),
            cues: Cues::new(PLAYER),
            frame: Frame {
                focused: true,
                ..Frame::default()
            },
            out: Vec::new(),
        }
    }
}

impl Director {
    /// Forget the last match.
    pub fn reset(&mut self) {
        self.cues = Cues::new(PLAYER);
        self.push(Message::Cut);
    }

    pub fn touch(&mut self, touch: Touch) {
        self.cues.touch(touch);
    }

    pub fn set_focused(&mut self, focused: bool) {
        if self.frame.focused != focused {
            self.frame.focused = focused;
            self.push(Message::Frame(self.frame));
        }
    }

    pub fn update(&mut self, moment: Moment) {
        self.cues
            .advance(moment.dt, moment.speed, moment.mirv_in_flight);
        if let Some(places) = moment.places {
            for event in moment.events {
                self.cues.hear(event, places, &moment.listener);
            }
            self.cues.watch(moment.invaders, places, &moment.listener);
        }
        let silence = self.cues.silence();
        // Pausing fades the place out.
        let scene = moment.scene.filter(|_| moment.speed > 0 && !silence);
        let targets = scene.map_or([0.; mix::LAYERS], |s| mix::targets(&s));
        if silence {
            // Afterwards the place comes back from nothing.
            self.smoother = Smoother::default();
        }
        if let Some(scene) = scene {
            self.cues.harbour(mix::harbour(&scene));
        }
        self.frame = Frame {
            layers: self.smoother.step(&targets, moment.dt),
            volumes: moment.volumes,
            focused: self.frame.focused,
            silence,
        };
        // The frame goes first, so that a shot meets the right silence.
        self.push(Message::Frame(self.frame));
        for message in self.cues.take() {
            self.push(message);
        }
    }

    /// How things were last said to stand.
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    fn push(&mut self, message: Message) {
        if self.out.len() >= KEPT {
            self.out.remove(0);
        }
        self.out.push(message);
    }

    /// Hand over everything for the mixer.
    pub fn take(&mut self) -> Vec<Message> {
        std::mem::take(&mut self.out)
    }
}
