//! Ties the cat to its windows, the mouse and the clock.

use crate::{
    intro::{Intro, IntroCue},
    pets,
    platform::{self, Signals},
    settings::{self, LARGEST, SMALLEST, Settings, size_from},
    skill,
    tray::{Command, Tray},
    update::{self, UpdateEvent, Updater},
};
use cat_cursor::{
    cat::{Activity, Cat, Input},
    figure::{ANCHOR, Figure, HALF_SIZE},
    pet::{Cue, Pet},
    render::{Canvas, Drawn, Renderer, unmultiply},
    signals::{Shake, ShakeDetector},
};
use glam::{DVec2, Vec2, dvec2};
use std::{
    error::Error,
    fs, iter,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, PhysicalPosition, PhysicalSize, Position},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, DeviceEvents},
    window::{Window, WindowAttributes, WindowId, WindowLevel},
};

/// Points a cat unit takes at a size of 100 % (matches the previous 60 % scale).
const UNIT: f64 = 0.9;
const DOT_HALF_SIZE: f32 = 7.0;
const NEST_HALF_SIZE: f32 = 72.0;
const TOY_HALF_SIZE: f32 = 48.0;
const TOY_ANCHOR: Vec2 = Vec2::new(48.0, 82.0);
const CURSOR_CHECK: Duration = Duration::from_millis(120);
/// How often to re-check the cursor shape while the pointer has not moved.
const CURSOR_IDLE_CHECK: Duration = Duration::from_millis(1000);
/// Scale factor applied smoothly when the pointer hovers a popup/context menu.
const MENU_SCALE: f64 = 0.58;
/// How often to check for a popup menu while the pointer is moving or a button changed.
const MENU_CHECK: Duration = Duration::from_millis(40);
/// How often to check for a popup menu that appeared or vanished under a still pointer.
const MENU_IDLE_CHECK: Duration = Duration::from_millis(2000);
/// Frame rates while the pet is settled and nothing needs smooth motion.
const SETTLING_FPS: f64 = 30.0;
const IDLE_FPS: f64 = 15.0;
const ASLEEP_FPS: f64 = 8.0;
/// How often to check whether a fullscreen movie or game is active.
const FULLSCREEN_CHECK: Duration = Duration::from_millis(1000);
/// Other topmost windows, such as tooltips, come up over the cat.
const ON_TOP_CHECK: Duration = Duration::from_millis(250);
/// Automatic update checks happen at most this often (in seconds, across launches).
const UPDATE_CHECK_INTERVAL: u64 = 24 * 60 * 60;

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What to do otherwise than the saved settings say, for this run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub follow: bool,
    /// Stay on the desktop and play on its own instead of following the pointer.
    pub roam: bool,
    pub size: Option<u32>,
    pub pet: Option<String>,
    /// Follow a made-up pointer, leaving the real one alone, and report how
    /// evenly the frames came.
    pub demo: bool,
    /// Quit by itself after so long.
    pub seconds: Option<f64>,
}

impl Options {
    pub fn from_args(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Options::default();
        let mut args = args;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--follow" => options.follow = true,
                "--roam" => options.roam = true,
                "--demo" => options.demo = true,
                "--size" => {
                    let size = args.next().and_then(|s| size_from(s.trim_end_matches('%')));
                    let wanted = || format!("--size takes percents from {SMALLEST} to {LARGEST}");
                    options.size = Some(size.ok_or_else(wanted)?);
                }
                "--cat" => {
                    options.pet = Some(args.next().ok_or("--cat takes the name of a pet; --pets lists them")?);
                }
                "--seconds" => {
                    let seconds = args.next().and_then(|s| s.parse().ok()).filter(|s: &f64| *s > 0.0);
                    options.seconds = Some(seconds.ok_or("--seconds takes a number")?);
                }
                _ => {
                    return Err(format!("unknown option {arg}; --help lists the ones there are"));
                }
            }
        }
        Ok(options)
    }

    fn over(&self, saved: &Settings) -> Settings {
        Settings {
            size: self.size.unwrap_or(saved.size),
            pet: self.pet.as_ref().unwrap_or(&saved.pet).clone(),
            replace: saved.replace && !self.follow && !self.demo,
            roam: !self.follow && (self.roam || saved.roam),
            // A saved hide carries over; demo runs stay visible on purpose.
            hidden: saved.hidden && !self.demo,
            yarn: saved.yarn,
            sound: saved.sound,
            swipe_to_nest: saved.swipe_to_nest,
            hide_on_fullscreen: saved.hide_on_fullscreen,
            startup_animation: saved.startup_animation,
            last_update_check: saved.last_update_check,
        }
    }
}

/// A small window that lets the mouse through, and what is drawn in it.
struct Stage {
    window: Arc<Window>,
    canvas: Canvas,
    /// Half its side, in cat units.
    half: f32,
    shown: bool,
    /// Last outer desktop corner passed to `set_outer_position` so stationary frames
    /// never force redundant WindowServer relayouts over apps like Chrome.
    last_corner: Option<DVec2>,
}

impl Stage {
    fn window(target: &ActiveEventLoop, title: &str) -> Result<Arc<Window>, Box<dyn Error>> {
        let attributes = WindowAttributes::default()
            .with_title(title)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_active(false)
            .with_visible(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(PhysicalSize::new(64, 64));
        let window = target.create_window(platform::attributes(attributes))?;
        window.set_cursor_hittest(false)?;
        Ok(Arc::new(window))
    }

    fn side(&self, unit: f64) -> u32 {
        (f64::from(self.half) * 2.0 * unit * platform::pixels(&self.window)).ceil() as u32
    }

    /// Draws `figure` with its origin `at` on the desktop.
    fn draw(&mut self, renderer: &Renderer, figure: &Figure, at: DVec2, anchor: Vec2, unit: f64) -> Drawn {
        self.draw_scaled(renderer, figure, at, anchor, unit, unit)
    }

    /// Draws `figure` at `draw_unit` inside a window sized for `stage_unit`, so
    /// temporary visual scaling (such as shrinking over popup menus) never resizes
    /// the OS window or recreates the GPU swapchain.
    fn draw_scaled(
        &mut self,
        renderer: &Renderer,
        figure: &Figure,
        at: DVec2,
        anchor: Vec2,
        stage_unit: f64,
        draw_unit: f64,
    ) -> Drawn {
        let pixels = platform::pixels(&self.window);
        let side = self.side(stage_unit);
        if self.window.inner_size().width != side {
            let _ = self.window.request_inner_size(PhysicalSize::new(side, side));
        }
        renderer.resize(&mut self.canvas, side);
        // Windows sit on whole pixels; the figure makes up for the rest.
        let exact = (at - anchor.as_dvec2() * stage_unit) * pixels;
        let corner = exact.floor();
        let origin = (exact - corner).as_vec2() + anchor * (stage_unit * pixels) as f32;
        let next_corner = corner / pixels;
        let moved_window = self.last_corner != Some(next_corner);
        let window = &self.window;
        let drawn = renderer.draw(&mut self.canvas, figure, origin, (draw_unit * pixels) as f32, || {
            if moved_window {
                window.set_outer_position(desktop(next_corner));
            }
        });
        if drawn == Drawn::Yes && moved_window {
            self.last_corner = Some(next_corner);
        }
        drawn
    }

    fn move_to(&mut self, next_corner: DVec2) {
        if self.last_corner != Some(next_corner) {
            self.last_corner = Some(next_corner);
            self.window.set_outer_position(desktop(next_corner));
        }
    }

    fn show(&mut self, shown: bool) {
        self.show_at(shown, false);
    }

    fn show_at(&mut self, shown: bool, below_cat: bool) {
        if self.shown != shown {
            self.shown = shown;
            if !shown {
                self.last_corner = None;
            }
            self.window.set_visible(shown);
            if shown {
                platform::show_overlay(&self.window, below_cat);
            }
        }
    }
}

fn desktop(at: DVec2) -> Position {
    if cfg!(target_os = "macos") {
        LogicalPosition::new(at.x, at.y).into()
    } else {
        PhysicalPosition::new(at.x as i32, at.y as i32).into()
    }
}

/// Returns the active display's `(origin, size)` in desktop coordinates.
fn display_rect(window: &Window, pointer: DVec2) -> (DVec2, DVec2) {
    let rect_of = |m: &winit::monitor::MonitorHandle| -> (DVec2, DVec2) {
        if cfg!(target_os = "macos") {
            let sf = m.scale_factor();
            let pos = m.position().to_logical::<f64>(sf);
            let size = m.size().to_logical::<f64>(sf);
            (dvec2(pos.x, pos.y), dvec2(size.width, size.height))
        } else {
            let pos = m.position();
            let size = m.size();
            (dvec2(f64::from(pos.x), f64::from(pos.y)), dvec2(f64::from(size.width), f64::from(size.height)))
        }
    };
    let chosen = window
        .available_monitors()
        .find(|m| {
            let (p, s) = rect_of(m);
            pointer.x >= p.x && pointer.x < p.x + s.x && pointer.y >= p.y && pointer.y < p.y + s.y
        })
        .or_else(|| window.current_monitor())
        .or_else(|| window.primary_monitor());
    chosen.map_or((dvec2(0.0, 0.0), dvec2(1440.0, 900.0)), |m| rect_of(&m))
}

/// Finds a cozy bottom-right corner spot on the active display (above macOS Dock / Windows taskbar).
fn nest_corner(window: &Window, pointer: DVec2, unit: f64, scale: f64) -> DVec2 {
    let (pos, size) = display_rect(window, pointer);
    let right = pos.x + size.x;
    let bottom = pos.y + size.y;
    dvec2(right - 68.0 * unit, bottom - 38.0 * unit - 56.0 * scale)
}

/// Playable bounds (in cat-unit screen coordinates) for the standalone interactive toy.
fn toy_bounds(window: &Window, pointer: DVec2, unit: f64, scale: f64) -> (Vec2, Vec2) {
    let (pos, size) = display_rect(window, pointer);
    let pad = 16.0 * scale;
    let bottom_pad = 54.0 * scale;
    let min = dvec2(pos.x + pad, pos.y + 30.0 * scale) / unit;
    let max = dvec2(pos.x + size.x - pad, pos.y + size.y - bottom_pad) / unit;
    (min.as_vec2(), max.as_vec2())
}

struct Scene {
    renderer: Renderer,
    cat_stage: Stage,
    /// Transient giant overlay stage used only during the startup intro so `cat_stage`
    /// stays at 1.0x and never suffers a window-resize texture stretch flash on handoff.
    intro_stage: Option<Stage>,
    /// Cozy bottom-right corner cat bed window (strictly below `cat_stage`).
    nest_stage: Stage,
    /// Standalone interactive toy ball window (moves freely across the desktop).
    toy_stage: Stage,
    /// None where the point is the system's cursor.
    dot_stage: Option<Stage>,
    tray: Tray,
    arrow: platform::Arrow,
    senses: platform::Senses,
    shakes: ShakeDetector,
    sounds: crate::sound::Sounds,
    cat: Cat,
    /// Active startup peek-and-walk intro choreography, cleared once finished.
    intro: Option<Intro>,
    /// Desktop units a point takes where the pointer is, and a cat unit.
    scale: f64,
    unit: f64,
    pointer: DVec2,
    /// Corner cat bed desktop position and appear/disappear progress (`0..1`).
    nest_screen: DVec2,
    nest_open: f32,
    nest_drawn: Option<(f32, u32, DVec2)>,
    /// Last rendered toy state `(pos, height, angle, opacity, side)` to skip idle redraws.
    toy_drawn: Option<(DVec2, f32, f32, f32, u32)>,
    toy_below_cat: bool,
    /// The side the dot was last drawn with.
    dot_drawn: Option<u32>,
    dot_wanted: bool,
    over_menu: bool,
    menu_scale: f64,
    menu_checked: Instant,
    last_buttons: [bool; 3],
    cursor_checked: Instant,
    on_top_checked: Instant,
    drawn: Instant,
    refresh: f64,
}

pub struct App {
    options: Options,
    /// As they are now, and as they will be the next time.
    settings: Settings,
    saved: Settings,
    /// The one on screen, which is another than the settings say if that is broken.
    pet: Pet,
    pets: pets::Watch,
    updater: Updater,
    shown: bool,
    fullscreen_paused: bool,
    fullscreen_checked: Instant,
    started: Instant,
    ticked: Instant,
    scene: Option<Scene>,
    gaps: Vec<f64>,
    failure: Option<Box<dyn Error>>,
}

impl App {
    pub fn new(options: Options) -> Result<Self, String> {
        let now = Instant::now();
        let interactive = !options.demo && options.seconds.is_none();
        if interactive {
            update::cleanup_old_binary();
            platform::sync_autostart();
        }
        let saved = Settings::load();
        let auto_check = interactive && unix_now().saturating_sub(saved.last_update_check) >= UPDATE_CHECK_INTERVAL;
        let settings = options.over(&saved);
        let pet = match pets::open(&settings.pet) {
            Err(e) if options.pet.is_some() => return Err(e),
            Err(_) => pets::open(settings::PET)?,
            Ok(pet) => pet,
        };
        let shown = !settings.hidden;
        Ok(App {
            options,
            settings,
            saved,
            pet,
            pets: pets::Watch::new(pets::folder()),
            updater: Updater::new(auto_check),
            shown,
            fullscreen_paused: false,
            fullscreen_checked: now - FULLSCREEN_CHECK,
            started: now,
            ticked: now,
            scene: None,
            gaps: vec![],
            failure: None,
        })
    }

    /// Reports on the run, once it is over.
    pub fn finish(mut self) -> Result<(), Box<dyn Error>> {
        self.scene = None;
        if let Some(failure) = self.failure.take() {
            return Err(failure);
        }
        if self.options.demo && !self.gaps.is_empty() {
            self.gaps.sort_by(f64::total_cmp);
            let at = |share: f64| self.gaps[((self.gaps.len() - 1) as f64 * share) as usize] * 1000.0;
            println!(
                "{} frames while moving; ms between them: median {:.2}, 99 % within {:.2}, longest {:.2}",
                self.gaps.len(),
                at(0.5),
                at(0.99),
                at(1.0)
            );
        }
        Ok(())
    }

    fn start(&mut self, target: &ActiveEventLoop) -> Result<Scene, Box<dyn Error>> {
        // The platform asks for just what it needs of them.
        target.listen_device_events(DeviceEvents::Never);
        let cat_window = Stage::window(target, "PawCursor")?;
        let (mut renderer, _) = Renderer::new(None)?;
        let surface = renderer.surface(cat_window.clone().into())?;
        let canvas = renderer.canvas(surface, 64)?;
        let cat_stage = Stage { window: cat_window, canvas, half: HALF_SIZE, shown: false, last_corner: None };
        let nest_window = Stage::window(target, "PawCursor Bed")?;
        let nest_surface = renderer.surface(nest_window.clone().into())?;
        let nest_canvas = renderer.canvas(nest_surface, 64)?;
        let nest_stage =
            Stage { window: nest_window, canvas: nest_canvas, half: NEST_HALF_SIZE, shown: false, last_corner: None };
        let toy_window = Stage::window(target, "PawCursor Toy")?;
        let toy_surface = renderer.surface(toy_window.clone().into())?;
        let toy_canvas = renderer.canvas(toy_surface, 64)?;
        let toy_stage =
            Stage { window: toy_window, canvas: toy_canvas, half: TOY_HALF_SIZE, shown: false, last_corner: None };
        let dot_stage = if platform::POINT_IS_CURSOR {
            None
        } else {
            let window = Stage::window(target, "PawCursor Point")?;
            let surface = renderer.surface(window.clone().into())?;
            let canvas = renderer.canvas(surface, 32)?;
            Some(Stage { window, canvas, half: DOT_HALF_SIZE, shown: false, last_corner: None })
        };

        let tray = Tray::new(&mut renderer, &self.settings, self.pets.entries(), &self.pet)?;
        let pointer = self.pointer().unwrap_or(dvec2(400.0, 400.0));
        let scale = platform::scale_at(pointer);
        let unit = scale * self.unit();
        let nest_screen = nest_corner(&cat_stage.window, pointer, unit, scale);
        let refresh = cat_stage
            .window
            .current_monitor()
            .or_else(|| target.primary_monitor())
            .and_then(|m| m.refresh_rate_millihertz())
            .map_or(60.0, |r| f64::from(r) / 1000.0);
        let mut cat = Cat::new((pointer / unit).as_vec2());
        cat.set_manner(self.pet.manner.clone());
        let intro = (self.settings.startup_animation
            && self.shown
            && !self.options.demo
            && self.options.seconds.is_none())
        .then(|| {
            let (disp_origin, disp_size) = display_rect(&cat_stage.window, pointer);
            let pixels = platform::pixels(&cat_stage.window);
            Intro::new(disp_origin, disp_size, scale, unit, pixels, NEST_HALF_SIZE)
        });
        let intro_stage = if intro.is_some() {
            let intro_window = Stage::window(target, "PawCursor Intro")?;
            let intro_surface = renderer.surface(intro_window.clone().into())?;
            let intro_canvas = renderer.canvas(intro_surface, 64)?;
            Some(Stage { window: intro_window, canvas: intro_canvas, half: HALF_SIZE, shown: false, last_corner: None })
        } else {
            None
        };
        let now = Instant::now();
        Ok(Scene {
            renderer,
            cat_stage,
            intro_stage,
            nest_stage,
            toy_stage,
            dot_stage,
            tray,
            arrow: platform::Arrow::default(),
            senses: platform::Senses::new(),
            shakes: ShakeDetector::default(),
            sounds: Default::default(),
            cat,
            intro,
            scale,
            unit,
            pointer,
            nest_screen,
            nest_open: 0.0,
            nest_drawn: None,
            toy_drawn: None,
            toy_below_cat: false,
            dot_drawn: None,
            dot_wanted: false,
            over_menu: false,
            menu_scale: 1.0,
            menu_checked: now - MENU_CHECK,
            last_buttons: [false; 3],
            cursor_checked: now - CURSOR_CHECK,
            on_top_checked: now,
            drawn: now - Duration::from_secs(1),
            refresh,
        })
    }

    fn unit(&self) -> f64 {
        UNIT * f64::from(self.settings.size) / 100.0
    }

    /// Changes a setting, now and for the next time.
    fn set(&mut self, change: impl Fn(&mut Settings)) {
        change(&mut self.settings);
        change(&mut self.saved);
        // Nothing is lost but the choice, and nobody would see a message.
        let _ = self.saved.save();
    }

    /// Shows the pet called `id`, or goes on with the one there is if that
    /// cannot be read.
    fn wear(&mut self, id: &str) {
        let Some(scene) = &mut self.scene else { return };
        let Ok(pet) = pets::open(id) else { return };
        scene.cat.set_manner(pet.manner.clone());
        scene.sounds = Default::default();
        // The old icon does until the next start.
        let _ = scene.tray.set_pet(&mut scene.renderer, &pet);
        self.pet = pet;
        scene.nest_drawn = None;
        scene.toy_drawn = None;
        scene.drawn = self.started;
    }

    /// Takes in what somebody did to the pets folder.
    fn look_at_pets(&mut self, now: Instant) {
        let Some(change) = self.pets.look(now) else { return };
        if let Some(scene) = &mut self.scene {
            // The old menu does until the next start.
            let _ = scene.tray.set_pets(change.entries, &self.settings.pet);
        }
        if change.changed.contains(&self.settings.pet) {
            self.wear(&self.settings.pet.clone());
        }
    }

    fn pointer(&self) -> Option<DVec2> {
        if !self.options.demo {
            return platform::pointer();
        }
        let t = self.started.elapsed().as_secs_f64().min(9.0);
        let unit = platform::scale_at(dvec2(600.0, 450.0));
        Some(dvec2(620.0 + 330.0 * (t * 1.3).sin(), 460.0 + 210.0 * (t * 2.1).sin()) * unit)
    }

    /// Returns when to come back, or None to quit.
    fn tick(&mut self) -> Option<Instant> {
        let now = Instant::now();
        if self.options.seconds.is_some_and(|s| (now - self.started).as_secs_f64() > s) {
            return None;
        }
        // While hidden or paused, keep any pending wake pending so global mouse
        // signals do not spin the loop; the first active frame clears it.
        if self.shown && !self.fullscreen_paused {
            platform::clear_wake();
        }
        let pointer = self.pointer();
        let dt = (now - self.ticked).as_secs_f32();
        self.ticked = now;
        let mut nest_command = None;
        let update_event = self.updater.poll(now);
        if self.updater.took_auto_check() {
            // Remember the automatic check so the next launches skip the network until tomorrow.
            let stamp = unix_now();
            self.set(|s| s.last_update_check = stamp);
        }
        if let Some(event) = update_event {
            match event {
                UpdateEvent::Label { text, enabled, tooltip } => {
                    self.scene.as_ref()?.tray.set_update_status(&text, enabled, &tooltip);
                }
                UpdateEvent::Restart => return None,
            }
        }
        while let Some(command) = self.scene.as_ref()?.tray.next() {
            match command {
                Command::Show(shown) => {
                    self.shown = shown;
                    // Remember the choice so the next launch starts the same way.
                    if self.settings.hidden != !shown {
                        self.set(|s| s.hidden = !shown);
                    }
                }
                Command::Replace(replace) => self.set(|s| s.replace = replace),
                Command::Roam(roam) => {
                    self.set(|s| s.roam = roam);
                    if roam {
                        // Entering desktop play leaves the cat bed.
                        self.scene.as_ref()?.tray.set_resting(false);
                    }
                }
                Command::Yarn(on) => self.set(|s| s.yarn = on),
                Command::Sound(on) => self.set(|s| s.sound = on),
                Command::Swipe(on) => self.set(|s| s.swipe_to_nest = on),
                Command::HideOnFullscreen(on) => {
                    self.set(|s| s.hide_on_fullscreen = on);
                    if !on {
                        self.fullscreen_paused = false;
                    }
                }
                Command::StartupAnimation(on) => self.set(|s| s.startup_animation = on),
                Command::Autostart(on) => {
                    let _ = platform::set_autostart(on);
                    self.scene.as_ref()?.tray.set_autostart(platform::autostart_enabled());
                }
                Command::Update => {
                    if let Some(event) = self.updater.on_click() {
                        match event {
                            UpdateEvent::Label { text, enabled, tooltip } => {
                                self.scene.as_ref()?.tray.set_update_status(&text, enabled, &tooltip);
                            }
                            UpdateEvent::Restart => return None,
                        }
                    }
                }
                Command::Nest(rest) => nest_command = Some(rest),
                Command::Size(size) => self.set(|s| s.size = size),
                Command::Pet(pet) => {
                    self.set(|s| s.pet = pet.clone());
                    self.wear(&pet);
                }
                Command::PetsFolder => {
                    if let Some(folder) = pets::folder().filter(|f| fs::create_dir_all(f).is_ok()) {
                        platform::open_folder(folder);
                    }
                }
                Command::CopySkill => platform::copy(&skill::text()),
                Command::ExportSkill => {
                    let folder = settings::folder().map(|folder| folder.join("skill"));
                    if let Some(folder) = folder.filter(|folder| skill::install(folder).is_ok()) {
                        platform::open_folder(folder);
                    }
                }
                Command::Quit => return None,
            }
        }
        self.look_at_pets(now);
        let size = self.unit();
        let scene = self.scene.as_mut()?;

        if !self.shown || !self.settings.hide_on_fullscreen || self.options.demo {
            self.fullscreen_paused = false;
        } else if now - self.fullscreen_checked >= FULLSCREEN_CHECK {
            self.fullscreen_checked = now;
            let probe = pointer.unwrap_or(scene.pointer);
            let was_paused = self.fullscreen_paused;
            self.fullscreen_paused = platform::is_fullscreen(probe);
            if was_paused && !self.fullscreen_paused {
                scene.cursor_checked = now - CURSOR_CHECK;
            }
        }

        if !self.shown || self.fullscreen_paused {
            if scene.intro.take().is_some() {
                scene.intro_stage = None;
                scene.cat.finish_intro((scene.pointer / scene.unit).as_vec2());
            }
            scene.sounds.stop();
            scene.arrow.show();
            scene.cat_stage.show(false);
            scene.nest_stage.show(false);
            scene.nest_drawn = None;
            scene.toy_stage.show(false);
            scene.toy_drawn = None;
            scene.over_menu = false;
            scene.menu_scale = 1.0;
            // Showing again starts from a clean slate: a pointer that moved
            // while the cat was hidden must not count toward a shake or swipe.
            scene.shakes = ShakeDetector::default();
            if let Some(stage) = &mut scene.dot_stage {
                stage.show(false);
            }
            return Some(now + Duration::from_millis(120));
        }

        if scene.intro.is_some() {
            if let Some(pointer) = pointer {
                scene.scale = platform::scale_at(pointer);
                scene.pointer = pointer;
            }
            let signals = scene.senses.read();
            let interrupted = nest_command.is_some()
                || scene.intro.as_ref().is_some_and(Intro::can_interrupt) && signals.buttons.contains(&true);
            if interrupted {
                scene.intro = None;
                scene.intro_stage = None;
                if scene.nest_stage.shown {
                    let empty = Figure::default();
                    let _ = scene.nest_stage.draw(
                        &scene.renderer,
                        &empty,
                        scene.nest_screen,
                        Vec2::splat(NEST_HALF_SIZE),
                        scene.unit,
                    );
                    scene.nest_stage.show(false);
                }
                scene.nest_drawn = None;
                scene.cat.finish_intro((scene.pointer / scene.unit).as_vec2());
                scene.cursor_checked = now - CURSOR_CHECK;
                scene.drawn = now - Duration::from_secs(1);
            } else if let Some(intro) = scene.intro.as_mut() {
                let frame = intro.step(dt, scene.pointer);
                if let Some(cue) = frame.cue {
                    let sound_cue = match cue {
                        IntroCue::Land => Cue::Pat,
                        IntroCue::Meow => Cue::Meow,
                    };
                    scene.sounds.play_cue(sound_cue, self.settings.sound && !self.options.demo);
                }
                scene.cat.step_intro(dt, frame.pose);
                scene.arrow.show();
                if let Some(stage) = &mut scene.dot_stage {
                    stage.show(false);
                }

                // Draw landing ripple + fading perspective paw prints strictly below the pet.
                if let Some(trail) = &frame.trail {
                    let anchor = Vec2::splat(NEST_HALF_SIZE);
                    let pixels = platform::pixels(&scene.nest_stage.window);
                    let exact = (frame.trail_center - anchor.as_dvec2() * frame.trail_unit) * pixels;
                    scene.nest_stage.move_to(exact.floor() / pixels);
                    let just_shown = !scene.nest_stage.shown;
                    scene.nest_stage.show_at(true, true);
                    if just_shown {
                        if let Some(stage) = &scene.intro_stage {
                            if stage.shown {
                                platform::show_overlay(&stage.window, false);
                            }
                        }
                    }
                    let trail_fig = Figure::intro_trail(trail);
                    let _ = scene.nest_stage.draw(
                        &scene.renderer,
                        &trail_fig,
                        frame.trail_center,
                        anchor,
                        frame.trail_unit,
                    );
                } else if scene.nest_stage.shown {
                    let empty = Figure::default();
                    let _ = scene.nest_stage.draw(
                        &scene.renderer,
                        &empty,
                        frame.trail_center,
                        Vec2::splat(NEST_HALF_SIZE),
                        frame.trail_unit,
                    );
                    scene.nest_stage.show(false);
                }

                if frame.done {
                    if scene.nest_stage.shown {
                        let empty = Figure::default();
                        let _ = scene.nest_stage.draw(
                            &scene.renderer,
                            &empty,
                            frame.trail_center,
                            Vec2::splat(NEST_HALF_SIZE),
                            frame.trail_unit,
                        );
                        scene.nest_stage.show(false);
                    }
                    scene.intro = None;
                    scene.nest_drawn = None;
                    scene.cat.finish_intro((scene.pointer / scene.unit).as_vec2());
                    // Render & reveal the normal 1.0x `cat_stage` first, then drop the giant
                    // `intro_stage` so the handoff is seamless with zero resize stretch flash.
                    let at = scene.cat.screen().as_dvec2() * scene.unit;
                    let pixels = platform::pixels(&scene.cat_stage.window);
                    let corner = at - ANCHOR.as_dvec2() * scene.unit;
                    scene.cat_stage.move_to((corner * pixels).floor() / pixels);
                    scene.cat_stage.show(true);
                    let figure = self.pet.figure(&scene.cat);
                    let _ = scene.cat_stage.draw(&scene.renderer, &figure, at, ANCHOR, scene.unit);
                    scene.intro_stage = None;
                    scene.cursor_checked = now - CURSOR_CHECK;
                    scene.drawn = now;
                } else if let Some(intro_stage) = &mut scene.intro_stage {
                    if !intro_stage.shown {
                        let pixels = platform::pixels(&intro_stage.window);
                        let corner = frame.screen_at - ANCHOR.as_dvec2() * frame.stage_unit;
                        intro_stage.move_to((corner * pixels).floor() / pixels);
                        intro_stage.show(true);
                    }
                    let figure = self.pet.figure(&scene.cat);
                    let _ = intro_stage.draw_scaled(
                        &scene.renderer,
                        &figure,
                        frame.screen_at,
                        ANCHOR,
                        frame.stage_unit,
                        frame.draw_unit,
                    );
                }
                return Some(now + Duration::from_secs_f64(1.0 / scene.refresh.min(60.0)));
            }
        }

        let prev_pointer = scene.pointer;
        if let Some(pointer) = pointer {
            // A roaming pet stays on the display it is on, whatever the pointer does.
            let at_cat = scene.cat.screen().as_dvec2() * scene.unit;
            scene.scale = platform::scale_at(if self.settings.roam { at_cat } else { pointer });
            scene.pointer = pointer;
        }
        let pointer_moved = scene.pointer != prev_pointer;
        let unit = scene.scale * size;
        if unit != scene.unit {
            scene.cat.rescale((scene.unit / unit) as f32);
            scene.unit = unit;
            if scene.cat.is_resting_in_nest() {
                scene.nest_screen = nest_corner(&scene.cat_stage.window, scene.nest_screen, scene.unit, scene.scale);
                scene.cat.set_nest_screen((scene.nest_screen / scene.unit).as_vec2());
                scene.nest_drawn = None;
            }
        }
        let signals = if self.options.demo {
            Signals::default()
        } else {
            let signals = scene.senses.read();
            // Drain scroll, click and volume events accumulated while hidden.
            if scene.cat_stage.shown { signals } else { Signals::default() }
        };
        let shake = if self.options.demo || signals.buttons.contains(&true) {
            // A drag can change direction many times without being a shake.
            scene.shakes = ShakeDetector::default();
            None
        } else {
            scene.shakes.detect(
                scene.pointer / scene.scale,
                (now - self.started).as_secs_f64(),
                self.settings.swipe_to_nest,
            )
        };

        // Nest rest is explicit. Ordinary desktop clicks must never end it.
        if let Some(rest) = scene.cat.nest_request(nest_command, shake) {
            if rest {
                let anchor =
                    if self.settings.roam { scene.cat.screen().as_dvec2() * scene.unit } else { scene.pointer };
                scene.nest_screen = nest_corner(&scene.cat_stage.window, anchor, scene.unit, scene.scale);
                scene.cat.go_to_nest((scene.nest_screen / scene.unit).as_vec2());
                scene.nest_drawn = None;
                scene.tray.set_resting(true);
                scene.cursor_checked = now - CURSOR_CHECK;
            } else {
                scene.cat.wake_from_nest();
                scene.tray.set_resting(false);
                scene.cursor_checked = now - CURSOR_CHECK;
            }
        }

        let input = Input {
            pointer: (scene.pointer / scene.unit).as_vec2(),
            buttons: signals.buttons,
            scroll: signals.scroll,
            loading: signals.loading,
            volume: signals.volume,
            shake: shake.filter(|&s| s != Shake::Nest),
        };
        scene.cat.yarn_enabled = self.settings.yarn;
        let roam = self.settings.roam;
        let anchor = if roam { scene.cat.screen().as_dvec2() * scene.unit } else { scene.pointer };
        let (bounds_min, bounds_max) = toy_bounds(&scene.cat_stage.window, anchor, scene.unit, scene.scale);
        scene.cat.set_bounds(bounds_min, bounds_max);
        scene.cat.set_roam(roam);
        scene.cat.update(dt, input);
        scene.sounds.update(&scene.cat, dt, input.volume.is_some(), self.settings.sound && !self.options.demo);

        // Animate the corner cat bed smoothly on appear/disappear; redraw 0 frames/s once settled!
        scene.nest_open = scene.cat.advance_nest_open(scene.nest_open, dt);
        let mut nest_pending = false;
        if scene.nest_open > 0.005 {
            // Make the window visible BEFORE acquiring the Metal swapchain texture:
            // on macOS a previously hidden window reports `Occluded` until un-hidden!
            let anchor = Vec2::splat(NEST_HALF_SIZE);
            let pixels = platform::pixels(&scene.nest_stage.window);
            let exact = (scene.nest_screen - anchor.as_dvec2() * scene.unit) * pixels;
            scene.nest_stage.move_to(exact.floor() / pixels);
            let just_shown = !scene.nest_stage.shown;
            scene.nest_stage.show_at(true, true);
            if just_shown && scene.cat_stage.shown {
                // Keep cat strictly above the freshly shown bed on Windows as well.
                platform::show_overlay(&scene.cat_stage.window, false);
            }
            let nest_side = scene.nest_stage.side(scene.unit);
            let needs_draw = scene.nest_drawn.map_or(true, |(open, side, pos)| {
                (open - scene.nest_open).abs() > 0.004 || side != nest_side || pos != scene.nest_screen
            });
            if needs_draw {
                let bed = self.pet.nest_figure(scene.nest_open);
                if scene.nest_stage.draw(&scene.renderer, &bed, scene.nest_screen, anchor, scene.unit) == Drawn::Yes {
                    scene.nest_drawn = Some((scene.nest_open, nest_side, scene.nest_screen));
                } else {
                    nest_pending = true;
                }
            }
        } else {
            if scene.nest_stage.shown {
                // Clear surface to transparent before hiding so re-showing never flashes a stale frame.
                let empty = Figure::default();
                let anchor = Vec2::splat(NEST_HALF_SIZE);
                let _ = scene.nest_stage.draw(&scene.renderer, &empty, scene.nest_screen, anchor, scene.unit);
            }
            scene.nest_stage.show(false);
            scene.nest_drawn = None;
        }

        // Render the independent interactive toy ball in its own lightweight window.
        let mut toy_pending = false;
        if let Some(yarn) = scene.cat.yarn.filter(|y| y.opacity > 0.01) {
            let toy_screen = yarn.pos.as_dvec2() * scene.unit;
            let below_cat = yarn.pos.y < scene.cat.screen().y;
            let pixels = platform::pixels(&scene.toy_stage.window);
            let exact = (toy_screen - TOY_ANCHOR.as_dvec2() * scene.unit) * pixels;
            scene.toy_stage.move_to(exact.floor() / pixels);
            let just_shown = !scene.toy_stage.shown;
            scene.toy_stage.show_at(true, below_cat);
            if just_shown || scene.toy_below_cat != below_cat {
                scene.toy_below_cat = below_cat;
                if below_cat {
                    platform::keep_below_cat(&scene.toy_stage.window);
                    if scene.cat_stage.shown {
                        platform::show_overlay(&scene.cat_stage.window, false);
                    }
                } else {
                    platform::keep_on_top(&scene.toy_stage.window);
                }
            }
            let toy_side = scene.toy_stage.side(scene.unit);
            let needs_draw = scene.toy_drawn.map_or(true, |(pos, h, ang, op, side)| {
                pos.distance(toy_screen) > 0.25
                    || (h - yarn.height).abs() > 0.08
                    || (ang - yarn.angle).abs() > 0.008
                    || (op - yarn.opacity).abs() > 0.008
                    || side != toy_side
            });
            if needs_draw {
                let fig = self.pet.toy_figure(yarn);
                if scene.toy_stage.draw(&scene.renderer, &fig, toy_screen, TOY_ANCHOR, scene.unit) == Drawn::Yes {
                    scene.toy_drawn = Some((toy_screen, yarn.height, yarn.angle, yarn.opacity, toy_side));
                } else {
                    toy_pending = true;
                }
            }
        } else {
            if scene.toy_stage.shown {
                let empty = Figure::default();
                let last_pos = scene.toy_drawn.map_or(scene.pointer, |(p, ..)| p);
                let _ = scene.toy_stage.draw(&scene.renderer, &empty, last_pos, TOY_ANCHOR, scene.unit);
            }
            scene.toy_stage.show(false);
            scene.toy_drawn = None;
        }

        let buttons_changed = signals.buttons != scene.last_buttons;
        scene.last_buttons = signals.buttons;
        let menu_due = if buttons_changed || pointer_moved { MENU_CHECK } else { MENU_IDLE_CHECK };
        if self.options.demo || self.settings.roam || scene.cat.is_resting_in_nest() {
            scene.over_menu = false;
        } else if now - scene.menu_checked >= menu_due {
            // Checking for a popup menu asks the WindowServer what is under the
            // pointer, which is costly: poll slowly while the pointer rests,
            // promptly while it moves or a button changes.
            scene.menu_checked = now;
            scene.over_menu = platform::over_menu(scene.pointer);
        }
        let (menu_scale, menu_animating) = step_menu_scale(scene.menu_scale, scene.over_menu, dt);
        scene.menu_scale = menu_scale;

        // Cap the cat Metal overlay at 60 Hz so ProMotion 120 Hz web scrolling (e.g. Chrome)
        // never competes with 120 fps transparent WindowServer overlay commits.
        let cat_fps = scene.refresh.min(60.0);
        let every = if menu_animating {
            1.0 / cat_fps
        } else {
            match scene.cat.activity() {
                Activity::Moving => 1.0 / cat_fps,
                Activity::Settling => 1.0 / cat_fps.min(SETTLING_FPS),
                Activity::Idle => 1.0 / IDLE_FPS,
                Activity::Asleep => 1.0 / ASLEEP_FPS,
            }
        };
        let since = (now - scene.drawn).as_secs_f64();
        // Track faster than the pose frame rate as soon as the cat is clearly on
        // the move, not only at full gallop, so quick sweeps and their first
        // frames land on the display's refresh grid instead of 60 Hz steps.
        // A roaming pet strolls at 60 fps positions; only its sprints go faster.
        let follow_floor = if self.settings.roam { 220.0 } else { 120.0 };
        let fast_follow = (pointer_moved || self.settings.roam)
            && !scene.cat.is_resting_in_nest()
            && scene.cat.speed > follow_floor;
        let at_full = scene.cat.screen().as_dvec2() * scene.unit;
        let at = if scene.cat.is_resting_in_nest() || self.settings.roam {
            at_full
        } else {
            scaled_cat_position(scene.pointer, at_full, scene.menu_scale)
        };
        let draw_unit = scene.unit * scene.menu_scale;
        // A timer that fires a hair early must not push the pose to the next
        // refresh (a skipped frame looks like a hitch during fast sweeps).
        let redraw = since + 0.002 >= every || !scene.cat_stage.shown;
        // On high-refresh displays, move the last rendered pose between
        // animation frames. Also position before showing an occluded surface.
        if !scene.cat_stage.shown || (fast_follow && !redraw) {
            let pixels = platform::pixels(&scene.cat_stage.window);
            let corner = at - ANCHOR.as_dvec2() * scene.unit;
            scene.cat_stage.move_to((corner * pixels).floor() / pixels);
            scene.cat_stage.show(true);
        }
        if redraw {
            let figure = self.pet.figure(&scene.cat);
            let drawn = scene.cat_stage.draw_scaled(&scene.renderer, &figure, at, ANCHOR, scene.unit, draw_unit);
            if drawn == Drawn::Yes {
                if scene.cat.activity() == Activity::Moving && since < 0.5 {
                    self.gaps.extend(self.options.demo.then_some(since));
                }
                scene.drawn = now;
            }
        }
        let wait = if fast_follow || (pointer_moved && scene.dot_wanted) {
            1.0 / scene.refresh.min(120.0)
        } else if menu_animating {
            1.0 / cat_fps
        } else if pointer_moved && scene.cat.is_resting_in_nest() {
            // Poll pointer smoothly at 60 Hz while moving in rest mode so wake-up swipes feel instant,
            // while the sleeping cat itself still only redraws at 12 fps.
            1.0 / 60.0
        } else if nest_pending || toy_pending || (scene.nest_open > 0.005 && scene.nest_open < 0.995) {
            1.0 / cat_fps
        } else if scene.cat.activity() == Activity::Asleep {
            // On macOS and Windows the mouse and button monitors wake the loop at
            // once, so a sleeping pet can rest between its slow pose frames. Linux
            // polls the pointer instead and keeps the old cadence.
            if cfg!(any(target_os = "macos", windows)) { every } else { 1.0 / 30.0 }
        } else {
            let remaining = (every - (now - scene.drawn).as_secs_f64()).max(0.0);
            if remaining > 0.001 { remaining } else { every }
        };

        // The arrow stays the user's own while the pet plays on the desktop by itself.
        let want_replace = self.settings.replace && !self.settings.roam && !scene.cat.is_resting_in_nest();
        scene.replace_arrow(want_replace, now, pointer_moved);
        if now - scene.on_top_checked > ON_TOP_CHECK {
            scene.on_top_checked = now;
            if scene.nest_stage.shown {
                platform::keep_below_cat(&scene.nest_stage.window);
            }
            if scene.toy_stage.shown && scene.toy_below_cat {
                platform::keep_below_cat(&scene.toy_stage.window);
            }
            for stage in iter::once(&scene.cat_stage).chain(&scene.dot_stage) {
                if stage.shown {
                    platform::keep_on_top(&stage.window);
                }
            }
            if scene.toy_stage.shown && !scene.toy_below_cat {
                platform::keep_on_top(&scene.toy_stage.window);
            }
        }
        Some(now + Duration::from_secs_f64(wait))
    }
}

fn step_menu_scale(current: f64, over_menu: bool, dt: f32) -> (f64, bool) {
    let goal = if over_menu { MENU_SCALE } else { 1.0 };
    let dt = f64::from(dt.clamp(0.0, 0.25));
    let mut next = goal + (current - goal) * (-18.0 * dt).exp();
    let animating = (next - goal).abs() >= 0.002;
    if !animating {
        next = goal;
    }
    (next, animating)
}

/// Scales the cat's stand-off offset around the pointer so paw slaps still land
/// on the pointer dot when the cat shrinks over a popup menu.
fn scaled_cat_position(pointer: DVec2, cat_at: DVec2, scale: f64) -> DVec2 {
    pointer + (cat_at - pointer) * scale
}

impl Scene {
    fn replace_arrow(&mut self, replace: bool, now: Instant, pointer_moved: bool) {
        let due = if pointer_moved { CURSOR_CHECK } else { CURSOR_IDLE_CHECK };
        // Without replacement the arrow is simply restored; that is cheap, so do it
        // at once — and leave `cursor_checked` alone so turning replacement back
        // on checks the cursor shape immediately instead of waiting a full second.
        let check = !replace || now - self.cursor_checked >= due;
        if check {
            if replace {
                self.cursor_checked = now;
            }
            if let Some(side) = self.arrow.wants_point(self.scale).filter(|_| replace) {
                let middle = Vec2::splat(side as f32 / 2.0);
                if let Ok(mut pixels) = self.renderer.image(&Figure::dot(), middle, self.scale as f32, side) {
                    unmultiply(&mut pixels);
                    self.arrow.set_point(side, pixels);
                }
            }
            // Without a cat to look at, the arrow must stay.
            self.dot_wanted = self.arrow.replace(replace && self.cat_stage.shown);
        }
        let Some(stage) = &mut self.dot_stage else { return };
        if self.dot_wanted {
            let side = stage.side(self.scale);
            if self.dot_drawn == Some(side) {
                let pixels = platform::pixels(&stage.window);
                let corner = self.pointer - f64::from(DOT_HALF_SIZE) * self.scale;
                stage.move_to((corner * pixels).round() / pixels);
            } else {
                let half = Vec2::splat(DOT_HALF_SIZE);
                if stage.draw(&self.renderer, &Figure::dot(), self.pointer, half, self.scale) == Drawn::Yes {
                    self.dot_drawn = Some(side);
                }
            }
        }
        stage.show(self.dot_wanted);
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, target: &ActiveEventLoop) {
        if self.scene.is_none() {
            match self.start(target) {
                Ok(scene) => self.scene = Some(scene),
                Err(failure) => {
                    self.failure = Some(failure);
                    target.exit();
                }
            }
        }
    }

    fn window_event(&mut self, _target: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(scene) = &mut self.scene else { return };
        if let WindowEvent::ScaleFactorChanged { mut inner_size_writer, .. } = event {
            // The size follows the pointer's display, not the window's.
            let (unit, scale) = (scene.unit, scene.scale);
            let dot = scene.dot_stage.as_mut().map(|stage| (stage, scale));
            for (stage, u) in [
                (&mut scene.cat_stage, unit),
                (&mut scene.nest_stage, unit),
                (&mut scene.toy_stage, unit),
            ]
            .into_iter()
            .chain(dot)
            {
                if stage.window.id() == id {
                    stage.last_corner = None;
                    let side = stage.side(u);
                    let _ = inner_size_writer.request_inner_size(PhysicalSize::new(side, side));
                }
            }
        }
    }

    fn about_to_wait(&mut self, target: &ActiveEventLoop) {
        if self.scene.is_none() {
            return;
        }
        match self.tick() {
            Some(next) => target.set_control_flow(ControlFlow::WaitUntil(next)),
            None => target.exit(),
        }
    }

    fn exiting(&mut self, _target: &ActiveEventLoop) {
        self.scene = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::from_args(args.iter().map(ToString::to_string))
    }

    #[test]
    fn nest_ignores_clicks_until_another_swipe_or_menu_command() {
        let mut cat = Cat::new(Vec2::ZERO);
        assert_eq!(cat.nest_request(None, Some(Shake::Nest)), Some(true));
        cat.go_to_nest(Vec2::new(300.0, 180.0));
        for _ in 0..180 {
            cat.update(1.0 / 60.0, Input::default());
        }
        assert!(cat.is_settled_in_nest());
        for button in 0..3 {
            for frame in 0..20 {
                let mut input = Input::at(Vec2::new(frame as f32 * 12.0, 100.0));
                input.buttons[button] = matches!(frame, 1 | 3 | 5..=14);
                input.scroll = if frame == 17 { 40.0 } else { 0.0 };
                assert_eq!(cat.nest_request(None, input.shake), None);
                cat.update(1.0 / 60.0, input);
                assert!(cat.is_settled_in_nest());
            }
        }
        assert_eq!(cat.nest_request(None, Some(Shake::Hard)), None);
        assert_eq!(cat.nest_request(None, Some(Shake::Nest)), Some(false));
        assert_eq!(cat.nest_request(Some(false), None), Some(false));
    }

    #[test]
    fn reads_its_options() {
        assert_eq!(parse(&[]), Ok(Options::default()));
        assert_eq!(parse(&["--follow"]), Ok(Options { follow: true, ..Default::default() }));
        assert_eq!(
            parse(&["--demo", "--seconds", "2.5"]),
            Ok(Options { demo: true, seconds: Some(2.5), ..Default::default() })
        );
        assert_eq!(
            parse(&["--size", "130%", "--cat", "orange"]),
            Ok(Options { size: Some(130), pet: Some("orange".into()), ..Default::default() })
        );
        assert!(parse(&["--size", "5"]).is_err());
        assert!(parse(&["--cat"]).is_err());
        assert!(parse(&["--seconds"]).is_err());
        assert!(parse(&["--seconds", "-1"]).is_err());
        assert!(parse(&["--what"]).is_err());
    }

    #[test]
    fn options_go_over_what_was_saved() {
        let saved = Settings { size: 80, pet: "orange".into(), replace: true, ..Default::default() };
        assert_eq!(Options::default().over(&saved), saved);
        let options = Options { size: Some(200), follow: true, ..Default::default() };
        assert_eq!(
            options.over(&saved),
            Settings { size: 200, pet: "orange".into(), replace: false, ..Default::default() }
        );
        let options = Options { pet: Some("fox".into()), ..Default::default() };
        assert_eq!(options.over(&saved).pet, "fox");
        let hidden = Settings { hidden: true, ..Default::default() };
        assert!(Options::default().over(&hidden).hidden, "a saved hide survives a normal restart");
        assert!(!Options { demo: true, ..Default::default() }.over(&hidden).hidden, "demo runs stay visible");
        let checked = Settings { last_update_check: 1_700_000_000, ..Default::default() };
        assert_eq!(Options::default().over(&checked).last_update_check, 1_700_000_000);
    }

    #[test]
    fn menu_scale_shrinks_and_restores_smoothly_around_pointer() {
        let mut scale = 1.0;
        let mut animating = false;
        for _ in 0..40 {
            (scale, animating) = step_menu_scale(scale, true, 1.0 / 60.0);
        }
        assert!(!animating);
        assert!((scale - MENU_SCALE).abs() < 1e-6);

        // Paw reach in cat units lands exactly on the pointer dot after scaling.
        let pointer = dvec2(500.0, 300.0);
        let unit = 0.9;
        let cat_at = dvec2(500.0 - 36.0 * unit, 300.0);
        let shrunk_at = scaled_cat_position(pointer, cat_at, scale);
        let paw_offset_units = (pointer - cat_at) / unit;
        let paw_tip = shrunk_at + paw_offset_units * (unit * scale);
        assert!((paw_tip - pointer).length() < 1e-6);

        for _ in 0..40 {
            (scale, animating) = step_menu_scale(scale, false, 1.0 / 60.0);
        }
        assert!(!animating);
        assert!((scale - 1.0).abs() < 1e-6);
    }
}
