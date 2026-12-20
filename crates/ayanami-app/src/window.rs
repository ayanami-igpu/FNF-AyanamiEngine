//! The winit window layer: surface management, keyboard, mouse and touch.
//!
//! The same code runs on desktop, Android and iOS. On mobile the GPU surface is
//! destroyed whenever the app goes to the background, so the whole [`Game`] is
//! rebuilt on `resumed` (the player lands back in the menu).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::assets::{Assets, RawAssets};
use crate::game::{load_settings, Game};
use crate::scene::{Nav, PointerPhase, UiEvent};

/// Id used for the mouse so that it never clashes with a touch id.
const MOUSE_ID: u64 = u64::MAX;

/// Everything that exists only while a window is open.
struct Live {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    game: Game,
}

struct App {
    raw: Arc<dyn RawAssets>,
    settings_path: Option<PathBuf>,
    live: Option<Live>,
    last_frame: Instant,
    mouse_down: bool,
    cursor: (f32, f32),
    touch_ui: bool,
    fatal: Option<String>,
}

/// Runs the game until the window closes. Blocks on desktop platforms.
pub fn run(event_loop: EventLoop<()>, raw: Arc<dyn RawAssets>, settings_path: Option<PathBuf>) -> Result<(), String> {
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        raw,
        settings_path,
        live: None,
        last_frame: Instant::now(),
        mouse_down: false,
        cursor: (0.0, 0.0),
        touch_ui: cfg!(any(target_os = "android", target_os = "ios")),
        fatal: None,
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    match app.fatal {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

impl App {
    fn create(&self, event_loop: &ActiveEventLoop) -> Result<Live, String> {
        let attributes = Window::default_attributes()
            .with_title("Friday Night Funkin' - Ayanami Engine (Rust)")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        let window = Arc::new(event_loop.create_window(attributes).map_err(|e| e.to_string())?);
        let (gfx, surface) = pollster::block_on(crate::gfx::Gfx::new_for_window(window.clone()))?;
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: gfx.format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
        };
        surface.configure(&gfx.device, &config);
        let settings = load_settings(self.settings_path.as_ref());
        let mut game = Game::new(gfx, Assets::new(self.raw.clone()), settings, self.settings_path.clone(), self.touch_ui)?;
        game.resize(config.width, config.height);
        Ok(Live { window, surface, config, game })
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, message: String) {
        log::error!("{message}");
        self.fatal = Some(message);
        event_loop.exit();
    }
}

fn lane_for_key(code: KeyCode) -> Option<usize> {
    match code {
        KeyCode::KeyA | KeyCode::ArrowLeft => Some(0),
        KeyCode::KeyS | KeyCode::ArrowDown => Some(1),
        KeyCode::KeyW | KeyCode::ArrowUp => Some(2),
        KeyCode::KeyD | KeyCode::ArrowRight => Some(3),
        _ => None,
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.live.is_some() {
            return;
        }
        match self.create(event_loop) {
            Ok(live) => {
                live.window.request_redraw();
                self.last_frame = Instant::now();
                self.live = Some(live);
            }
            Err(e) => self.fail(event_loop, e),
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        // The surface is invalid while suspended (Android destroys the native window).
        if let Some(mut live) = self.live.take() {
            live.game.ui_event(UiEvent::Blur);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(live) = self.live.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    live.config.width = size.width;
                    live.config.height = size.height;
                    live.surface.configure(&live.game.gfx.device, &live.config);
                    live.game.resize(size.width, size.height);
                }
            }
            WindowEvent::Focused(false) => live.game.ui_event(UiEvent::Blur),
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else { return };
                let down = event.state == ElementState::Pressed;
                if let Some(lane) = lane_for_key(code) {
                    if event.repeat {
                        return;
                    }
                    live.game.lane_key(lane, down);
                } else if down && !event.repeat {
                    let nav = match code {
                        KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => Some(Nav::Accept),
                        KeyCode::Escape | KeyCode::Backspace => Some(Nav::Back),
                        _ => None,
                    };
                    if let Some(nav) = nav {
                        live.game.ui_event(UiEvent::Nav(nav));
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                if dy > 0.0 {
                    live.game.ui_event(UiEvent::Nav(Nav::Up));
                } else if dy < 0.0 {
                    live.game.ui_event(UiEvent::Nav(Nav::Down));
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as f32, position.y as f32);
                if self.mouse_down {
                    live.game.pointer(PointerPhase::Move, MOUSE_ID, self.cursor.0, self.cursor.1);
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let phase = if state == ElementState::Pressed { PointerPhase::Down } else { PointerPhase::Up };
                self.mouse_down = state == ElementState::Pressed;
                live.game.pointer(phase, MOUSE_ID, self.cursor.0, self.cursor.1);
            }
            WindowEvent::Touch(touch) => {
                if !self.touch_ui {
                    // The first touch on a desktop touch screen switches on the touch overlay.
                    self.touch_ui = true;
                    live.game.touch_ui = true;
                }
                let phase = match touch.phase {
                    TouchPhase::Started => PointerPhase::Down,
                    TouchPhase::Moved => PointerPhase::Move,
                    TouchPhase::Ended | TouchPhase::Cancelled => PointerPhase::Up,
                };
                live.game.pointer(phase, touch.id, touch.location.x as f32, touch.location.y as f32);
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f32();
                self.last_frame = now;
                live.game.frame(dt);
                if live.game.quit {
                    event_loop.exit();
                    return;
                }
                match live.surface.get_current_texture() {
                    Ok(frame) => {
                        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
                        live.game.gfx.render(&view, (live.config.width, live.config.height));
                        live.window.pre_present_notify();
                        frame.present();
                    }
                    Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                        live.surface.configure(&live.game.gfx.device, &live.config);
                    }
                    Err(wgpu::SurfaceError::OutOfMemory) => {
                        self.fail(event_loop, "the GPU ran out of memory".to_string());
                        return;
                    }
                    Err(e) => log::warn!("skipped a frame: {e}"),
                }
                live.window.request_redraw();
            }
            _ => {}
        }
    }
}
