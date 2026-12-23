//! The window and its event loop: events go to the [`Shell`], and each frame
//! it is advanced, its map drawn and its interface laid over it.

use crate::{
    render::Options,
    settings::Settings,
    shell::Shell,
    sound::device::Output,
    ui::{
        canvas::{Canvas, PANES},
        hand::Pointer,
    },
};
use atomos::{
    frame::FrameScheduler,
    input::Input,
    renderer::{Layer, LayerInvalidation, Renderer},
};
use std::{sync::Arc, time::Instant};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalSize},
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{CursorIcon, Window, WindowId},
};

/// Screens a second the arrow keys pan by.
const PAN_SPEED: f32 = 0.8;

pub fn run() -> Result<(), String> {
    let mut app = App::default();
    let events = EventLoop::new().map_err(|e| e.to_string())?;
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    app.error.map_or(Ok(()), Err)
}

#[derive(Default)]
struct App {
    view: Option<View>,
    error: Option<String>,
}

struct View {
    window: Arc<Window>,
    renderer: Renderer,
    shell: Shell,
    /// One layer per interface pane, bottom first.
    layers: Vec<Layer>,
    last: Instant,
    input: Input,
    frames: FrameScheduler,
    minimized: bool,
    /// Which world texture is behind the interface.
    background: u64,
    speakers: Output,
    /// The mouse pointer's present shape.
    cursor: CursorIcon,
    /// The settings as last written.
    saved: Settings,
}

impl View {
    fn new(window: Arc<Window>) -> Self {
        let size = window.inner_size();
        let dpi = window.scale_factor() as f32;
        let mut renderer = pollster::block_on(Renderer::new(window.clone()));
        let options = Options::for_device(renderer.adapter_info().device_type);
        let mut shell = Shell::new([size.width, size.height], dpi, options);
        let speakers = Output::start();
        let saved = Settings::load();
        saved.apply(&mut shell.state);
        renderer.set_scale_factor(f64::from(shell.scale()));
        let layers = (0..PANES)
            .map(|_| renderer.new_layer_top(LayerInvalidation::Automatic))
            .collect();
        shell.cache.scribe = Some(renderer.new_layer_bottom(LayerInvalidation::Manual));
        let mut frames = FrameScheduler::new();
        frames.sync_display(&window);
        frames.request_redraw();
        Self {
            input: Input::new(window.scale_factor()),
            window,
            renderer,
            shell,
            layers,
            last: Instant::now(),
            frames,
            minimized: false,
            background: 0,
            speakers,
            cursor: CursorIcon::Default,
            saved,
        }
    }

    fn resize(&mut self) {
        let size = self.window.inner_size();
        self.minimized = size.width == 0 || size.height == 0;
        if self.minimized {
            self.release_input();
            return;
        }
        self.renderer.resize(size.width, size.height);
        self.shell.resize(
            self.renderer.gpu().0,
            [size.width, size.height],
            self.window.scale_factor() as f32,
        );
        self.renderer
            .set_scale_factor(f64::from(self.shell.scale()));
        self.frames.request_redraw();
    }

    /// The pointer in interface units.
    fn pointer(&self, logical: (f32, f32)) -> [f32; 2] {
        let zoom = self.shell.scale() / self.window.scale_factor() as f32;
        [logical.0 / zoom, logical.1 / zoom]
    }

    /// Pass on what arrived with one event, in order.
    fn deliver(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::CursorMoved { .. } => {
                let p = self.pointer(self.input.mouse_position());
                self.shell.pointer_moved(p);
            }
            WindowEvent::CursorLeft { .. } => self.shell.pointer_left(),
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let p = self.pointer(self.input.mouse_position());
                self.shell.pointer_moved(p);
                match state {
                    ElementState::Pressed => self.shell.press(),
                    ElementState::Released => self.shell.release(self.input.shift()),
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                let p = self.pointer(self.input.mouse_position());
                self.shell.pointer_moved(p);
                self.shell.right_click();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.,
                };
                self.shell.wheel(lines);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let PhysicalKey::Code(code) = event.physical_key
                    && (!event.repeat
                        || matches!(
                            code,
                            KeyCode::BracketLeft | KeyCode::BracketRight | KeyCode::Backspace
                        ))
                {
                    self.shell.key(code);
                }
                if let Some(text) = &event.text {
                    self.shell.typed(text);
                }
            }
            _ => {}
        }
    }

    fn redraw(&mut self) -> Result<(), String> {
        self.frames.begin_frame();
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32().min(0.25);
        self.last = now;

        let held = |a, b| self.input.is_key_down(a) || self.input.is_key_down(b);
        let axis = |minus: bool, plus: bool| f32::from(i8::from(plus) - i8::from(minus));
        let pan = [
            axis(
                held(KeyCode::KeyA, KeyCode::ArrowLeft),
                held(KeyCode::KeyD, KeyCode::ArrowRight),
            ),
            axis(
                held(KeyCode::KeyW, KeyCode::ArrowUp),
                held(KeyCode::KeyS, KeyCode::ArrowDown),
            ),
        ];
        // With a nation's file open, A is the order to attack.
        if !(self.input.is_key_down(KeyCode::KeyA)
            && self.shell.state.selection != Default::default())
        {
            self.shell.pan(pan.map(|v| v * PAN_SPEED * dt));
        }

        let (device, queue) = self.renderer.gpu();
        let (device, queue) = (device.clone(), queue.clone());
        self.shell.update(&device, &queue, dt);
        self.speakers.send(self.shell.sound.take());
        self.remember();
        if self.background != self.shell.background {
            self.background = self.shell.background;
            self.renderer.set_background(self.shell.world_view());
        }
        let panes = self.shell.interface();
        let cursor = match self.shell.cursor() {
            Pointer::Arrow => CursorIcon::Default,
            Pointer::Select => CursorIcon::Pointer,
            Pointer::Send => CursorIcon::Crosshair,
            Pointer::Barred => CursorIcon::NotAllowed,
            Pointer::Carry => CursorIcon::Grabbing,
        };
        if cursor != self.cursor {
            self.cursor = cursor;
            self.window.set_cursor(cursor);
        }
        for (layer, ops) in self.layers.iter().zip(&panes) {
            Canvas::paint(ops, layer);
        }
        let shell = &mut self.shell;
        let outcome = self
            .renderer
            .render_with(|encoder| shell.render(&device, &queue, encoder))
            .map_err(|e| e.to_string())?;
        self.frames.finish_frame(outcome);
        // The map and the clock are always moving.
        self.frames.request_redraw();
        self.input.end_frame();
        Ok(())
    }

    /// Write the settings down when they change.
    fn remember(&mut self) {
        let now = Settings::of(&self.shell.state);
        if now != self.saved {
            self.saved = now;
            now.save();
        }
    }

    /// Away from the window, the room is quiet.
    fn focus(&mut self, focused: bool) {
        self.shell.sound.set_focused(focused);
        self.speakers.send(self.shell.sound.take());
    }

    fn release_input(&mut self) {
        self.input.release_all();
        self.input.end_frame();
        self.shell.focus_lost();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Salient")
            .with_inner_size(LogicalSize::new(1360., 800.))
            .with_min_inner_size(LogicalSize::new(960., 680.));
        match events.create_window(attributes) {
            Ok(window) => self.view = Some(View::new(Arc::new(window))),
            Err(e) => {
                self.error = Some(e.to_string());
                events.exit();
            }
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(view) = &mut self.view else { return };
        view.frames.handle_event(&event);
        if view.input.handle_event(&event) {
            view.frames.request_redraw();
        }
        view.deliver(&event);
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Focused(false) => {
                view.release_input();
                view.focus(false);
            }
            WindowEvent::Focused(true) => view.focus(true),
            WindowEvent::Resized(PhysicalSize { .. }) | WindowEvent::ScaleFactorChanged { .. } => {
                view.resize();
                view.frames.sync_display(&view.window);
            }
            WindowEvent::Moved(_) => view.frames.sync_display(&view.window),
            WindowEvent::RedrawRequested if !view.minimized => {
                if let Err(e) = view.redraw() {
                    self.error = Some(e);
                    events.exit();
                }
            }
            _ => {}
        }
        if view.shell.quit {
            events.exit();
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let Some(view) = &self.view else { return };
        if view.minimized {
            events.set_control_flow(ControlFlow::Wait);
            return;
        }
        if view.frames.should_draw_now() {
            view.window.request_redraw();
        }
        events.set_control_flow(view.frames.control_flow());
    }
}
