mod cli;
mod editor;
mod gizmo;
mod mesh;
mod model_render;
mod render;
mod textures;
mod ui;

use atomic::document::Document;
use atomos::{
    frame::FrameScheduler,
    input::Input,
    renderer::{Layer, LayerInvalidation, Renderer},
};
use editor::Editor;
use render::WorldRenderer;
use std::{process::ExitCode, sync::Arc, time::Instant};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalSize},
    event::{DeviceEvent, DeviceId, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{CursorGrabMode, Window, WindowId},
};

const LOOK_SENSITIVITY: f32 = 0.002;
const MAPS: [(&str, &str); 2] = [
    ("Movement lab", "movement.json"),
    ("District 07", "district07.json"),
];
fn map_path(index: usize) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scenes")
        .join(MAPS[index].1)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Atomic • {e}");
            ExitCode::FAILURE
        }
    }
}
fn run() -> Result<(), String> {
    let Some(doc) = cli::run()? else {
        return Ok(());
    };
    let mut app = App {
        doc: Some(doc),
        view: None,
        error: None,
    };
    let events = EventLoop::new().map_err(|e| e.to_string())?;
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    app.error.map_or(Ok(()), Err)
}

struct App {
    doc: Option<Document>,
    view: Option<View>,
    error: Option<String>,
}
struct View {
    window: Arc<Window>,
    renderer: Renderer,
    world: WorldRenderer,
    editor: Editor,
    revision: (u64, u64, u64),
    overlay: Layer,
    input: Input,
    frames: FrameScheduler,
    last_frame: Option<Instant>,
    grabbed: bool,
    minimized: bool,
    repaint: bool,
}

fn logical_size(window: &Window) -> [f32; 2] {
    let size = window.inner_size().to_logical::<f32>(window.scale_factor());
    [size.width.max(1.), size.height.max(1.)]
}

impl View {
    fn new(window: Arc<Window>, doc: Document) -> Self {
        let size = window.inner_size();
        let editor = Editor::new(doc, logical_size(&window));
        let mut renderer = pollster::block_on(Renderer::new(window.clone()));
        let (device, queue) = renderer.gpu();
        let world = WorldRenderer::new(device, queue, size.width, size.height, editor.scene());
        renderer.set_background(Some(&world.color));
        let overlay = renderer.new_layer_top(LayerInvalidation::Manual);
        let mut frames = FrameScheduler::new();
        frames.sync_display(&window);
        let input = Input::new(window.scale_factor());
        Self {
            window,
            renderer,
            world,
            editor,
            overlay,
            frames,
            input,
            revision: (0, 0, 0),
            last_frame: None,
            grabbed: false,
            minimized: false,
            repaint: true,
        }
    }

    fn sync_cursor(&mut self) {
        if self.grabbed == self.editor.captured {
            return;
        }
        let capture = self.editor.captured;
        let result = if capture {
            self.window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| self.window.set_cursor_grab(CursorGrabMode::Confined))
        } else {
            self.window.set_cursor_grab(CursorGrabMode::None)
        };
        if let Err(e) = result {
            self.editor.message = format!("Mouse capture unavailable • {e}");
            if capture {
                self.editor.captured = false;
                return;
            }
        }
        self.window.set_cursor_visible(!capture);
        self.grabbed = capture;
    }

    fn redraw(&mut self, events: &ActiveEventLoop) -> Result<(), String> {
        self.frames.begin_frame();
        let now = Instant::now();
        let dt = self
            .last_frame
            .map_or(1. / 60., |last| (now - last).as_secs_f32().min(0.1));
        let moving = self.editor.update(&self.input, dt, look_delta(&self.input));
        let refresh = self.repaint
            || self.grabbed != self.editor.captured
            || (!self.input.events().is_empty() && !self.editor.captured)
            || self.editor.play.is_some()
            || self.editor.viewer.is_some()
            || self.editor.previewing_clip();
        self.input.end_frame();
        self.sync_cursor();
        if self.editor.exit {
            events.exit();
            return Ok(());
        }
        self.last_frame = moving.then_some(now);
        if moving {
            self.frames.request_redraw();
        }
        let e = &mut self.editor;
        if self.revision != e.revision() {
            if e.preview().is_none() || self.revision.0 != e.revision().0 {
                self.world.rebuild(self.renderer.gpu().0, e.scene());
                self.window
                    .set_title(&format!("Atomic  /  {}", e.scene().name));
            }
            if let Some((index, obj)) = e.preview() {
                self.world.preview(self.renderer.gpu().1, index, obj);
            }
            self.revision = e.revision();
        }
        if refresh {
            ui::draw(e, &self.overlay);
            self.repaint = false;
        }
        let selection = if e.play.is_some() || e.viewer.is_some() {
            None
        } else {
            e.selected
        };
        let (device, queue) = self.renderer.gpu();
        self.world.update_models(device, queue, e);
        self.world.update_camera(
            self.renderer.gpu().1,
            &e.view(),
            e.area(),
            e.layout.size,
            selection,
        );
        let outcome = self
            .renderer
            .render_with(|enc| self.world.draw(enc))
            .map_err(|e| e.to_string())?;
        self.frames.finish_frame(outcome);
        Ok(())
    }
}

fn look_delta(input: &Input) -> (f32, f32) {
    let (dx, dy) = input.raw_mouse_delta();
    // Some Windows pointers deliver absolute coordinates as raw motion.
    // For a jump larger than a full turn, use the actual cursor displacement.
    if dx.abs().max(dy.abs()) * LOOK_SENSITIVITY > std::f32::consts::TAU {
        input.mouse_delta()
    } else {
        (dx, dy)
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        let Some(doc) = self.doc.take() else { return };
        let attrs = Window::default_attributes()
            .with_title(format!("Atomic  /  {}", doc.scene().name))
            .with_inner_size(LogicalSize::new(1360., 800.))
            .with_min_inner_size(LogicalSize::new(960., 680.));
        match events.create_window(attrs) {
            Ok(window) => self.view = Some(View::new(Arc::new(window), doc)),
            Err(e) => {
                self.error = Some(e.to_string());
                events.exit();
            }
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(v) = &mut self.view else { return };
        v.frames.handle_event(&event);
        if v.input.handle_event(&event) {
            v.frames.request_redraw();
        }
        match event {
            WindowEvent::DroppedFile(path) if v.editor.play.is_none() && !v.editor.closing => {
                if let Err(e) = v.editor.import_glb(&path) {
                    v.editor.message = e;
                }
                v.repaint = true;
                v.frames.request_redraw();
            }
            WindowEvent::CloseRequested => {
                v.editor.request_close();
                v.sync_cursor();
                if v.editor.exit {
                    events.exit();
                } else {
                    v.repaint = true;
                    v.frames.request_redraw();
                }
            }
            WindowEvent::Focused(false)
            | WindowEvent::Resized(PhysicalSize { width: 0, .. })
            | WindowEvent::Resized(PhysicalSize { height: 0, .. }) => {
                if matches!(event, WindowEvent::Resized(_)) {
                    v.minimized = true;
                }
                v.editor.captured = false;
                v.editor.cancel_drag();
                v.sync_cursor();
                v.input.release_all();
                v.input.end_frame();
                v.last_frame = None;
                v.repaint = true;
            }
            WindowEvent::Resized(size) => {
                v.editor.cancel_drag();
                v.minimized = false;
                v.renderer.resize(size.width, size.height);
                if v.world.resize(v.renderer.gpu().0, size.width, size.height) {
                    v.renderer.set_background(Some(&v.world.color));
                }
                v.editor.layout = ui::Layout::new(logical_size(&v.window));
                v.repaint = true;
                v.frames.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                v.renderer.set_scale_factor(scale_factor);
                v.editor.layout = ui::Layout::new(logical_size(&v.window));
                v.frames.sync_display(&v.window);
                v.repaint = true;
            }
            WindowEvent::Moved(_) => v.frames.sync_display(&v.window),
            WindowEvent::RedrawRequested if !v.minimized => {
                if let Err(e) = v.redraw(events) {
                    self.error = Some(e);
                    events.exit();
                }
            }
            _ => {}
        }
    }
    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let Some(v) = &mut self.view
            && v.grabbed
            && matches!(event, DeviceEvent::MouseMotion { .. })
        {
            v.input.handle_device_event(&event);
            v.frames.request_redraw();
        }
    }
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if let Some(v) = &self.view {
            if v.minimized {
                events.set_control_flow(ControlFlow::Wait);
                return;
            }
            if v.frames.should_draw_now() {
                v.window.request_redraw();
            }
            events.set_control_flow(v.frames.control_flow());
        }
    }
}

#[test]
fn large_pointer_readings_do_not_spin_the_camera() {
    let mut input = Input::new(1.);
    input.handle_device_event(&DeviceEvent::MouseMotion { delta: (27., -3.) });
    assert_eq!(look_delta(&input), (27., -3.));
    input.end_frame();
    for (x, y) in [(400., 400.), (520., 415.)] {
        input.handle_event(&WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: winit::dpi::PhysicalPosition::new(x, y),
        });
    }
    input.handle_device_event(&DeviceEvent::MouseMotion {
        delta: (40000., 31000.),
    });
    assert_eq!(look_delta(&input), (120., 15.));
}
