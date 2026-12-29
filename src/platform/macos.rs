use super::Signals;
use block2::RcBlock;
use cat_cursor::volume::{Change, Output, Volume};
use glam::{DVec2, dvec2};
use objc2::{
    MainThreadMarker,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
};
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSCursor, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSPasteboard,
    NSPasteboardTypeString, NSRunningApplication, NSView, NSWindow, NSWindowCollectionBehavior, NSWorkspace,
    NSWorkspaceApplicationKey, NSWorkspaceWillLaunchApplicationNotification,
};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect};
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayBounds, CGDisplayHideCursor, CGDisplayShowCursor, CGError, CGEvent, CGEventSource,
    CGEventSourceStateID, CGEventType, CGGetDisplaysWithPoint, CGMainDisplayID, CGMouseButton,
    CGRectMakeWithDictionaryRepresentation, CGWindowID, CGWindowListCopyWindowInfo, CGWindowListOption,
    kCGMainMenuWindowLevel, kCGNullWindowID, kCGPopUpMenuWindowLevel, kCGWindowAlpha, kCGWindowBounds,
    kCGWindowIsOnscreen, kCGWindowLayer, kCGWindowOwnerPID,
};
use objc2_foundation::{NSObjectProtocol, NSNotification, NSOperationQueue, NSPoint, NSString};
use std::{
    env,
    ffi::c_void,
    fs, io,
    path::PathBuf,
    process::Command,
    ptr::{self, NonNull},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicI32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use winit::{
    event_loop::EventLoopBuilder,
    platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS, WindowAttributesExtMacOS},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Window, WindowAttributes},
};

/// Above menus and the Dock, below nothing but the system's own cursor.
const LEVEL: isize = 2001;

/// Whether the system shows our own point as its cursor.
pub const POINT_IS_CURSOR: bool = false;

/// The system gives the arrow back by itself when a process ends, however it
/// ends, so nothing needs to stand guard here.
pub fn run_guard() -> bool {
    false
}

/// What it prints goes to whatever started it.
pub fn attach_console() {}

pub fn open_folder(folder: PathBuf) {
    // `open` is done in a moment, but not in the middle of a frame.
    thread::spawn(move || Command::new("open").arg(folder).status());
}

pub fn open_url(url: &str) {
    let url = url.to_string();
    thread::spawn(move || Command::new("open").arg(url).status());
}

const AUTOSTART_LABEL: &str = "local.pawcursor";

fn autostart_plist_path() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("HOME")?).join("Library/LaunchAgents").join(format!("{AUTOSTART_LABEL}.plist")))
}

fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn render_launch_agent_plist(exe: &str) -> String {
    let escaped = xml_escape(exe);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{AUTOSTART_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{escaped}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>ProcessType</key>
  <string>Interactive</string>
</dict>
</plist>
"#
    )
}

pub fn autostart_enabled() -> bool {
    autostart_plist_path().is_some_and(|path| path.is_file())
}

pub fn set_autostart(enabled: bool) -> io::Result<()> {
    let path = autostart_plist_path().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME not set"))?;
    if !enabled {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        };
    }
    let exe = env::current_exe()?;
    let exe_str = exe.to_str().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "non-UTF-8 executable path"))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, render_launch_agent_plist(exe_str))
}

/// Keeps the LaunchAgent path up to date if the user moved the app (e.g. into `/Applications`).
pub fn sync_autostart() {
    let Some(path) = autostart_plist_path().filter(|p| p.is_file()) else { return };
    let Ok(exe) = env::current_exe() else { return };
    let Some(exe_str) = exe.to_str() else { return };
    // Never overwrite a valid LaunchAgent with a temporary DMG mount path.
    if exe_str.starts_with("/Volumes/") {
        return;
    }
    let desired = render_launch_agent_plist(exe_str);
    if fs::read_to_string(&path).ok().as_deref() != Some(desired.as_str()) {
        let _ = fs::write(path, desired);
    }
}

/// Puts `text` on the clipboard.
pub fn copy(text: &str) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: the type is a constant of the system.
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
}

/// The event loop goes on while a menu is open.
pub fn before_menu() {}

pub fn prepare(builder: &mut EventLoopBuilder<()>) {
    builder.with_activation_policy(ActivationPolicy::Accessory).with_activate_ignoring_other_apps(false);
}

pub fn attributes(attributes: WindowAttributes) -> WindowAttributes {
    attributes.with_has_shadow(false)
}

fn ns_window(window: &Window) -> Option<Retained<NSWindow>> {
    let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    // SAFETY: winit's handle is its live content view, and winit only hands it
    // out on the main thread.
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    view.window()
}

fn set_overlay_level(window: &Window, level: isize, bring_front: bool) {
    if let Some(window) = ns_window(window) {
        if window.level() != level {
            window.setLevel(level);
            window.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle
                    | NSWindowCollectionBehavior::FullScreenAuxiliary,
            );
        }
        if bring_front {
            // Accessory apps are never active, so plain `set_visible(true)` (`orderFront:`)
            // can leave a previously hidden overlay behind other apps or occluded.
            window.orderFrontRegardless();
        }
    }
}

pub fn keep_on_top(window: &Window) {
    set_overlay_level(window, LEVEL, false);
}

/// Keeps the corner cat bed above all normal windows/Dock while staying strictly beneath the cat.
pub fn keep_below_cat(window: &Window) {
    set_overlay_level(window, LEVEL - 1, false);
}

/// Brings an overlay window cleanly back on screen after being hidden.
pub fn show_overlay(window: &Window, below_cat: bool) {
    set_overlay_level(window, if below_cat { LEVEL - 1 } else { LEVEL }, true);
}

pub fn pointer() -> Option<DVec2> {
    let event = CGEvent::new(None)?;
    let at = CGEvent::location(Some(&event));
    Some(dvec2(at.x, at.y))
}

fn is_popup_menu_layer(layer: i32) -> bool {
    // AppKit NSMenu popups, context menus, submenus, and menu bar dropdowns live at
    // `kCGPopUpMenuWindowLevel` (101), with nested overlays/submenus occasionally up to +4.
    (kCGPopUpMenuWindowLevel..=kCGPopUpMenuWindowLevel + 4).contains(&layer)
}

fn is_popup_menu_bounds(x: f64, y: f64, width: f64, height: f64, at: DVec2) -> bool {
    if width < 24.0 || height < 16.0 || (width >= 900.0 && height >= 600.0) {
        return false;
    }
    at.x >= x && at.x <= x + width && at.y >= y && at.y <= y + height
}

fn cg_to_cocoa(at: DVec2, primary_height: f64) -> NSPoint {
    NSPoint::new(at.x, primary_height - at.y)
}

fn is_popup_menu_dict(dict: &CFDictionary, at: DVec2) -> bool {
    let layer = unsafe {
        let ptr = dict.value(ptr::from_ref(kCGWindowLayer).cast());
        (!ptr.is_null()).then(|| &*ptr.cast::<CFNumber>()).and_then(CFNumber::as_i32)
    };
    let Some(layer) = layer else { return false };
    if !is_popup_menu_layer(layer) {
        return false;
    }

    let onscreen = unsafe {
        let ptr = dict.value(ptr::from_ref(kCGWindowIsOnscreen).cast());
        ptr.is_null() || (&*ptr.cast::<CFBoolean>()).as_bool()
    };
    if !onscreen {
        return false;
    }

    let alpha = unsafe {
        let ptr = dict.value(ptr::from_ref(kCGWindowAlpha).cast());
        if ptr.is_null() { 1.0 } else { (&*ptr.cast::<CFNumber>()).as_f64().unwrap_or(1.0) }
    };
    if alpha <= 0.01 {
        return false;
    }

    let bounds = unsafe {
        let ptr = dict.value(ptr::from_ref(kCGWindowBounds).cast());
        if ptr.is_null() {
            None
        } else {
            let mut rect = CGRect::default();
            let bounds_dict: &CFDictionary = &*ptr.cast();
            CGRectMakeWithDictionaryRepresentation(Some(bounds_dict), &mut rect).then_some(rect)
        }
    };
    bounds.is_some_and(|rect| is_popup_menu_bounds(rect.origin.x, rect.origin.y, rect.size.width, rect.size.height, at))
}

/// Whether `at` (in global desktop points) currently hovers the interactive area
/// of an on-screen popup menu (right-click context menu, submenu, or tray dropdown).
///
/// Uses WindowServer's real click hit-testing (`NSWindow::windowNumberAtPoint`) so
/// transparent drop-shadow padding around menus does not trigger false positives.
pub fn over_menu(at: DVec2) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let primary_height = CGDisplayBounds(CGMainDisplayID()).size.height;
    if primary_height <= 0.0 {
        return false;
    }
    let hit = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(cg_to_cocoa(at, primary_height), 0, mtm);
    if hit <= 0 {
        return false;
    }
    let Some(list) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionIncludingWindow, hit as CGWindowID) else {
        return false;
    };
    if list.count() == 0 {
        return false;
    }
    // SAFETY: `CGWindowListCopyWindowInfo` returns a CFArray of CFDictionary entries.
    let dict_ptr = unsafe { list.value_at_index(0) };
    if dict_ptr.is_null() {
        return false;
    }
    // SAFETY: Element 0 is a valid CFDictionary for the lifetime of `list`.
    let dict: &CFDictionary = unsafe { &*dict_ptr.cast() };
    is_popup_menu_dict(dict, at)
}

fn is_fullscreen_candidate_layer(layer: i32) -> bool {
    // Normal app windows / macOS fullscreen spaces / borderless games live at layer 0;
    // exclusive/shielding fullscreen overlays sit above the menu bar (24) and below our cat (2001).
    // Explicitly excludes desktop/wallpaper (< 0), Dock (20), and Menubar (24) regardless of OS locale.
    layer == 0 || (layer > kCGMainMenuWindowLevel && layer < LEVEL as i32)
}

fn covers_display(rect: CGRect, display: CGRect) -> bool {
    const EPS: f64 = 2.0;
    rect.size.width >= display.size.width - EPS
        && rect.size.height >= display.size.height - EPS
        && rect.origin.x <= display.origin.x + EPS
        && rect.origin.y <= display.origin.y + EPS
        && rect.origin.x + rect.size.width >= display.origin.x + display.size.width - EPS
        && rect.origin.y + rect.size.height >= display.origin.y + display.size.height - EPS
}

/// On notched MacBooks, native fullscreen spaces sit below the camera housing (~32..44pt)
/// while hiding the menu bar.
fn covers_below_notch(rect: CGRect, display: CGRect) -> bool {
    const EPS: f64 = 2.0;
    const MAX_NOTCH: f64 = 46.0;
    rect.origin.x <= display.origin.x + EPS
        && rect.origin.x + rect.size.width >= display.origin.x + display.size.width - EPS
        && rect.origin.y >= display.origin.y - EPS
        && rect.origin.y <= display.origin.y + MAX_NOTCH
        && rect.origin.y + rect.size.height >= display.origin.y + display.size.height - EPS
}

fn is_menubar_on_display(rect: CGRect, display: CGRect) -> bool {
    rect.size.width >= display.size.width * 0.5
        && rect.size.height > 0.0
        && rect.size.height <= 64.0
        && rect.origin.x < display.origin.x + display.size.width
        && rect.origin.x + rect.size.width > display.origin.x
        && rect.origin.y >= display.origin.y - 2.0
        && rect.origin.y <= display.origin.y + 4.0
}

fn display_at(at: DVec2) -> CGDirectDisplayID {
    let mut display: CGDirectDisplayID = 0;
    let mut count: u32 = 0;
    let err = unsafe { CGGetDisplaysWithPoint(CGPoint { x: at.x, y: at.y }, 1, &mut display, &mut count) };
    if err == CGError::Success && count > 0 { display } else { CGMainDisplayID() }
}

/// PIDs of normal foreground-capable user apps (excludes Dock, Window Server, Wallpaper,
/// Control Center, Spotlight, etc. independently of system language).
fn regular_app_pids(own_pid: i32) -> Vec<i32> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .map(|app| app.processIdentifier())
        .filter(|&pid| pid != own_pid)
        .collect()
}

/// Whether the display under `at` is currently occupied by a fullscreen movie, game,
/// or native macOS fullscreen space.
pub fn is_fullscreen(at: DVec2) -> bool {
    let display = display_at(at);
    let display_bounds = CGDisplayBounds(display);
    if display_bounds.size.width <= 0.0 || display_bounds.size.height <= 0.0 {
        return false;
    }
    let options = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(options, kCGNullWindowID) else {
        return false;
    };
    let own_pid = std::process::id() as i32;
    // Asking NSWorkspace for every running app is a costly LaunchServices query;
    // only do it once a window is actually big enough to be fullscreen.
    let mut regular_pids: Option<Vec<i32>> = None;
    let mut has_menubar = false;
    let mut has_below_notch_cover = false;

    for i in 0..list.count() {
        // SAFETY: `CGWindowListCopyWindowInfo` returns a CFArray of CFDictionary entries.
        let dict_ptr = unsafe { list.value_at_index(i) };
        if dict_ptr.is_null() {
            continue;
        }
        // SAFETY: Each element is a valid CFDictionary for the lifetime of `list`.
        let dict: &CFDictionary = unsafe { &*dict_ptr.cast() };

        let onscreen = unsafe {
            let ptr = dict.value(ptr::from_ref(kCGWindowIsOnscreen).cast());
            ptr.is_null() || (&*ptr.cast::<CFBoolean>()).as_bool()
        };
        if !onscreen {
            continue;
        }

        let alpha = unsafe {
            let ptr = dict.value(ptr::from_ref(kCGWindowAlpha).cast());
            if ptr.is_null() { 1.0 } else { (&*ptr.cast::<CFNumber>()).as_f64().unwrap_or(1.0) }
        };
        if alpha <= 0.01 {
            continue;
        }

        let layer = unsafe {
            let ptr = dict.value(ptr::from_ref(kCGWindowLayer).cast());
            (!ptr.is_null()).then(|| &*ptr.cast::<CFNumber>()).and_then(CFNumber::as_i32)
        };
        let Some(layer) = layer else { continue };

        let bounds = unsafe {
            let ptr = dict.value(ptr::from_ref(kCGWindowBounds).cast());
            if ptr.is_null() {
                None
            } else {
                let mut rect = CGRect::default();
                let bounds_dict: &CFDictionary = &*ptr.cast();
                CGRectMakeWithDictionaryRepresentation(Some(bounds_dict), &mut rect).then_some(rect)
            }
        };
        let Some(rect) = bounds else { continue };

        if layer == kCGMainMenuWindowLevel && is_menubar_on_display(rect, display_bounds) {
            has_menubar = true;
            continue;
        }

        if !is_fullscreen_candidate_layer(layer) {
            continue;
        }

        let fullscreen = covers_display(rect, display_bounds);
        let notch = !fullscreen && covers_below_notch(rect, display_bounds);
        if !fullscreen && !notch {
            continue;
        }

        let pid = unsafe {
            let ptr = dict.value(ptr::from_ref(kCGWindowOwnerPID).cast());
            (!ptr.is_null()).then(|| &*ptr.cast::<CFNumber>()).and_then(CFNumber::as_i32)
        };
        let pids = regular_pids.get_or_insert_with(|| regular_app_pids(own_pid));
        if !pid.is_some_and(|pid| pids.contains(&pid)) {
            continue;
        }

        if fullscreen {
            return true;
        }
        has_below_notch_cover = true;
    }

    has_below_notch_cover && !has_menubar
}

#[repr(C)]
struct AudioProperty {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(
        object: u32,
        property: *const AudioProperty,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

/// A property of an audio device that is four bytes long.
fn audio(object: u32, selector: &[u8; 4], scope: &[u8; 4], element: u32) -> Option<[u8; 4]> {
    let property =
        AudioProperty { selector: u32::from_be_bytes(*selector), scope: u32::from_be_bytes(*scope), element };
    let (mut size, mut data) = (4, [0; 4]);
    // SAFETY: it writes at most `size` bytes, and every pointer is live.
    let status =
        unsafe { AudioObjectGetPropertyData(object, &property, 0, ptr::null(), &mut size, data.as_mut_ptr().cast()) };
    (status == 0 && size == 4).then_some(data)
}

fn volume() -> Option<(u32, Output)> {
    let id = u32::from_ne_bytes(audio(1, b"dOut", b"glob", 0)?);
    if id == 0 {
        return None;
    }
    let scalar = |selector, channel| {
        audio(id, selector, b"outp", channel).map(f32::from_ne_bytes).filter(|n| (0.0..=1.0).contains(n))
    };
    let level = scalar(b"vmvc", 0).or_else(|| scalar(b"volm", 0)).or_else(|| {
        let l = scalar(b"volm", 1)?;
        Some((l + scalar(b"volm", 2).unwrap_or(l)) * 0.5)
    });
    let muted = audio(id, b"mute", b"outp", 0).map(|value| u32::from_ne_bytes(value) != 0);
    Some((id, Output { level, muted }))
}

// NX_SUBTYPE_AUX_CONTROL_BUTTONS. data1 packs the media key and its transition.
// This monitor only observes system-defined media events, never typed text.
fn media_key(data: isize) -> Option<Change> {
    if (data >> 8) & 255 != 0x0a {
        return None;
    }
    match data >> 16 {
        0 => Some(Change::Up),
        1 => Some(Change::Down),
        7 if data & 1 == 0 => Some(Change::ToggleMute),
        _ => None,
    }
}

pub struct Senses {
    /// Passive global scroll monitor (never blocks or delays events in Chrome/other apps).
    scroll_monitor: Option<Retained<AnyObject>>,
    /// Passive global pointer monitor: only wakes the loop early when the mouse moves or clicks.
    pointer_monitor: Option<Retained<AnyObject>>,
    /// Signed scroll delta accumulated in fixed-point hundredths of a pixel.
    scroll_delta: Arc<AtomicI32>,
    scrolls: u32,
    clicks: [Button; 2],
    volume: Option<(u32, Output)>,
    key: Arc<AtomicI32>,
    control_click: Option<bool>,
    volume_checked: Instant,
    loading: bool,
    loading_checked: Instant,
    /// NSWorkspace launch-notification observers, kept alive until drop.
    launch_observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    /// PIDs of regular apps seen launching and not yet finished (with when they started).
    pending_launches: Arc<Mutex<Vec<(i32, Instant)>>>,
}

impl Senses {
    pub fn new() -> Self {
        let now = Instant::now();
        let scroll_delta = Arc::new(AtomicI32::new(0));
        let key = Arc::new(AtomicI32::new(-1));
        let scroll_monitor = MainThreadMarker::new().and_then(|_| {
            let accum = Arc::clone(&scroll_delta);
            let pending = Arc::clone(&key);
            let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
                // SAFETY: AppKit passes a valid NSEvent pointer to the monitor handler.
                let event = unsafe { event.as_ref() };
                super::wake();
                if event.r#type() == NSEventType::SystemDefined {
                    if event.subtype().0 == 8 && media_key(event.data1()).is_some() {
                        pending.store(event.data1() as i32, Ordering::Relaxed);
                    }
                    return;
                }
                let dy = event.scrollingDeltaY();
                let dx = event.scrollingDeltaX();
                // Negate macOS scrollingDeltaY so scrolling down a page is positive
                // (matching browser WheelEvent.deltaY for both trackpad and mouse wheel).
                let raw = if dy.abs() >= 1e-4 { -dy } else { -dx };
                let scale = if event.hasPreciseScrollingDeltas() { 1.0 } else { 18.0 };
                let px = raw * scale;
                if px.abs() >= 0.4 {
                    let fixed = (px * 100.0).round().clamp(-500_000.0, 500_000.0) as i32;
                    accum.fetch_add(fixed, Ordering::Relaxed);
                }
            });
            NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
                NSEventMask::ScrollWheel | NSEventMask::SystemDefined,
                &handler,
            )
        });
        // A sleeping or idle pet otherwise waits for its next scheduled frame
        // (up to ~83 ms) before it notices that the pointer started moving.
        let pointer_monitor = MainThreadMarker::new().and_then(|_| {
            let handler = RcBlock::new(move |_event: NonNull<NSEvent>| super::wake());
            NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
                NSEventMask::MouseMoved
                    | NSEventMask::LeftMouseDragged
                    | NSEventMask::RightMouseDragged
                    | NSEventMask::OtherMouseDragged
                    | NSEventMask::LeftMouseDown
                    | NSEventMask::LeftMouseUp
                    | NSEventMask::RightMouseDown
                    | NSEventMask::RightMouseUp
                    | NSEventMask::OtherMouseDown
                    | NSEventMask::OtherMouseUp,
                &handler,
            )
        });
        // Track launches by notification rather than scanning every running app
        // each second: enumerating NSRunningApplication objects hits LaunchServices.
        let pending_launches: Arc<Mutex<Vec<(i32, Instant)>>> = Arc::new(Mutex::new(Vec::new()));
        let launch_observers = MainThreadMarker::new().map_or_else(Vec::new, |_| {
            let center = NSWorkspace::sharedWorkspace().notificationCenter();
            let queue = NSOperationQueue::mainQueue();
            let pending = Arc::clone(&pending_launches);
            let handler = RcBlock::new(move |note: NonNull<NSNotification>| {
                // SAFETY: AppKit passes a valid NSNotification pointer to the observer block.
                let note = unsafe { note.as_ref() };
                let Some(info) = note.userInfo() else { return };
                // SAFETY: NSWorkspaceApplicationKey is a constant NSString key for this dictionary.
                let key = unsafe { &*(NSWorkspaceApplicationKey as *const NSString).cast::<AnyObject>() };
                let Some(app) = info.objectForKey(key).and_then(|obj| obj.downcast::<NSRunningApplication>().ok())
                else {
                    return;
                };
                if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
                    return;
                }
                if let Ok(mut list) = pending.lock() {
                    let pid = app.processIdentifier();
                    if !list.iter().any(|(seen, _)| *seen == pid) {
                        list.push((pid, Instant::now()));
                    }
                }
            });
            // SAFETY: the notification center is live and the block only touches the shared list.
            let token = unsafe {
                center.addObserverForName_object_queue_usingBlock(
                    Some(NSWorkspaceWillLaunchApplicationNotification),
                    None,
                    Some(&queue),
                    &handler,
                )
            };
            vec![token]
        });
        Senses {
            scroll_monitor,
            pointer_monitor,
            scroll_delta,
            scrolls: scrolls(),
            clicks: clicks().map(Button::new),
            volume: volume(),
            key,
            control_click: None,
            volume_checked: now,
            loading: false,
            loading_checked: now,
            launch_observers,
            pending_launches,
        }
    }

    /// Whether an app is bouncing in the Dock.
    ///
    /// Only apps that just announced themselves as launching are checked, so
    /// the expensive LaunchServices queries stay quiet while nothing launches.
    fn launching(&mut self) -> bool {
        // Some never say that they are done.
        const AT_MOST: f64 = 15.0;
        let Ok(mut pending) = self.pending_launches.lock() else { return false };
        let now = Instant::now();
        pending.retain(|&(pid, since)| {
            if now.saturating_duration_since(since).as_secs_f64() > AT_MOST {
                return false;
            }
            let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else {
                return false;
            };
            app.activationPolicy() == NSApplicationActivationPolicy::Regular && !app.isFinishedLaunching()
        });
        !pending.is_empty()
    }

    pub fn read(&mut self) -> Signals {
        let now = Instant::now();
        let held = |button| CGEventSource::button_state(CGEventSourceStateID::CombinedSessionState, button);
        let mut signals = Signals {
            buttons: [CGMouseButton::Left, CGMouseButton::Right, CGMouseButton::Center].map(held),
            ..Default::default()
        };
        for (i, count) in clicks().into_iter().enumerate() {
            signals.buttons[i] = self.clicks[i].sample(count, signals.buttons[i]);
        }
        if !signals.buttons[0] {
            self.control_click = None;
        } else if *self
            .control_click
            .get_or_insert_with(|| NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Control))
        {
            signals.buttons[0] = false;
            signals.buttons[1] = true;
        }
        let delta = self.scroll_delta.swap(0, Ordering::Relaxed);
        if delta != 0 {
            signals.scroll = delta as f32 / 100.0;
        } else if self.scroll_monitor.is_none() {
            let scrolls = scrolls();
            if scrolls != self.scrolls {
                signals.scroll = 40.0;
            }
            self.scrolls = scrolls;
        }
        let key = media_key(self.key.swap(-1, Ordering::Relaxed) as isize);
        if key.is_some() || now - self.volume_checked > Duration::from_millis(200) {
            self.volume_checked = now;
            let next = volume();
            if let (Some((old_id, old)), Some((new_id, new))) = (self.volume, next) {
                if old_id == new_id {
                    signals.volume = new.changed_from(old);
                }
            }
            self.volume = next;
            if signals.volume.is_none() {
                if let Some(change) = key {
                    // Only fall back to the key when the associated control is unavailable.
                    let output = next.map(|(_, o)| o).unwrap_or_default();
                    if (change == Change::ToggleMute && output.muted.is_none())
                        || (change != Change::ToggleMute && output.level.is_none())
                    {
                        signals.volume = Some(Volume::key(change));
                    }
                }
            }
        }
        if now - self.loading_checked > Duration::from_millis(1000) {
            self.loading_checked = now;
            self.loading = self.launching();
        }
        signals.loading = self.loading;
        signals
    }
}

impl Drop for Senses {
    fn drop(&mut self) {
        for monitor in [self.scroll_monitor.take(), self.pointer_monitor.take()].into_iter().flatten() {
            // SAFETY: `monitor` is the exact token returned by `addGlobalMonitorForEventsMatchingMask_handler`.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
        if !self.launch_observers.is_empty() {
            let center = NSWorkspace::sharedWorkspace().notificationCenter();
            for observer in self.launch_observers.drain(..) {
                let any: &AnyObject = observer.as_ref();
                // SAFETY: each token was returned by this center's addObserver method.
                unsafe { center.removeObserver(any) };
            }
        }
    }
}

/// A down counter and a physical state can change in different polls. Only
/// the counter starts a press. Physical state sustains it through a drag.
struct Button {
    count: u32,
    down: bool,
}

impl Button {
    fn new(count: u32) -> Self {
        Self { count, down: false }
    }

    fn sample(&mut self, count: u32, held: bool) -> bool {
        if count != self.count {
            // A second press may arrive before we sample the release. Give
            // the cat one frame of release, then consume the new press.
            if self.down {
                self.down = false;
                return false;
            }
            self.count = count;
            self.down = true;
        } else {
            self.down &= held;
        }
        self.down
    }
}

fn clicks() -> [u32; 2] {
    [CGEventType::LeftMouseDown, CGEventType::RightMouseDown]
        .map(|kind| CGEventSource::counter_for_event_type(CGEventSourceStateID::CombinedSessionState, kind))
}

fn scrolls() -> u32 {
    CGEventSource::counter_for_event_type(CGEventSourceStateID::CombinedSessionState, CGEventType::ScrollWheel)
}

/// Desktop units a cat unit takes on the display `at` is on.
pub fn scale_at(_at: DVec2) -> f64 {
    1.0
}

/// Pixels a desktop unit takes in `window`.
pub fn pixels(window: &Window) -> f64 {
    window.scale_factor()
}

type Connection = unsafe extern "C" fn() -> i32;
type SetProperty = unsafe extern "C" fn(i32, i32, *const CFString, *const CFType) -> CGError;
type IsVisible = unsafe extern "C" fn() -> u32;

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void;
}

fn symbol(name: &std::ffi::CStr) -> Option<*mut c_void> {
    const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
    // SAFETY: the name is a C string, and any image may be searched.
    let found = unsafe { dlsym(RTLD_DEFAULT, name.as_ptr()) };
    (!found.is_null()).then_some(found)
}

/// Only the app in front may hide the cursor, unless its connection to the
/// window server says otherwise. There is no public way to say so.
fn may_hide() -> bool {
    static MAY: OnceLock<bool> = OnceLock::new();
    *MAY.get_or_init(|| {
        let (Some(connection), Some(set)) = (symbol(c"CGSMainConnectionID"), symbol(c"CGSSetConnectionProperty"))
        else {
            return false;
        };
        let key: CFRetained<CFString> = CFString::from_static_str("SetsCursorInBackground");
        // SAFETY: these are the functions' signatures in every macOS that has
        // them, and both objects live through the call.
        unsafe {
            let connection = std::mem::transmute::<*mut c_void, Connection>(connection)();
            let set = std::mem::transmute::<*mut c_void, SetProperty>(set);
            let yes: &CFType = CFBoolean::new(true);
            set(connection, connection, &*key, yes) == CGError::Success
        }
    })
}

fn visible() -> bool {
    static VISIBLE: OnceLock<Option<IsVisible>> = OnceLock::new();
    let function = VISIBLE.get_or_init(|| {
        // SAFETY: CGCursorIsVisible takes nothing and returns a boolean_t.
        symbol(c"CGCursorIsVisible").map(|f| unsafe { std::mem::transmute::<*mut c_void, IsVisible>(f) })
    });
    // SAFETY: as above.
    function.map_or(true, |f| unsafe { f() } != 0)
}

fn cursor_geom(cursor: &NSCursor) -> (i64, i64, i64, i64) {
    let (spot, size) = (cursor.hotSpot(), cursor.image().size());
    let round = |v: f64| (v * 4.0) as i64;
    (round(spot.x), round(spot.y), round(size.width), round(size.height))
}

fn signature(cursor: &NSCursor) -> (i64, i64, i64, i64, usize) {
    let (sx, sy, sw, sh) = cursor_geom(cursor);
    let bytes = cursor.image().TIFFRepresentation().map_or(0, |d| d.length());
    (sx, sy, sw, sh, bytes)
}

/// Takes the arrow off the screen, and only the arrow: a text or resize cursor
/// says something the cat does not.
#[derive(Default)]
pub struct Arrow {
    hidden: bool,
    own: Option<(i64, i64, i64, i64, usize)>,
}

impl Arrow {
    /// See `POINT_IS_CURSOR`.
    pub fn wants_point(&self, _scale: f64) -> Option<u32> {
        None
    }

    pub fn set_point(&mut self, _side: u32, _pixels: Vec<u8>) {}

    /// Hides the arrow if it is `wanted`, and says whether the caller has to
    /// draw the point instead.
    pub fn replace(&mut self, wanted: bool) -> bool {
        if wanted && self.is_current() {
            self.hide();
        } else {
            self.show();
        }
        self.hidden
    }

    /// Whether the system shows the arrow now, or would.
    fn is_current(&mut self) -> bool {
        if MainThreadMarker::new().is_none() {
            return false;
        }
        let own = *self.own.get_or_insert_with(|| signature(&NSCursor::arrowCursor()));
        #[allow(deprecated)]
        NSCursor::currentSystemCursor().map_or(true, |c| {
            // Skip expensive TIFF encoding whenever hotspot/size already rule out the arrow cursor.
            let geom = cursor_geom(&c);
            geom == (own.0, own.1, own.2, own.3) && c.image().TIFFRepresentation().map_or(0, |d| d.length()) == own.4
        })
    }

    fn hide(&mut self) {
        if !may_hide() {
            return;
        }
        let display = CGMainDisplayID();
        if self.hidden {
            // The system brings it back as apps come to the front and the Dock
            // or Mission Control shows. Hides are counted, so undo ours first.
            if !visible() {
                return;
            }
            CGDisplayShowCursor(display);
        }
        self.hidden = CGDisplayHideCursor(display) == CGError::Success;
    }

    pub fn show(&mut self) {
        if self.hidden {
            CGDisplayShowCursor(CGMainDisplayID());
            self.hidden = false;
        }
    }
}

impl Drop for Arrow {
    fn drop(&mut self) {
        self.show();
    }
}

#[test]
fn only_volume_key_down_produces_feedback() {
    assert_eq!(media_key(0x0a00), Some(Change::Up));
    assert_eq!(media_key(0x10a01), Some(Change::Down));
    assert_eq!(media_key(0x70a00), Some(Change::ToggleMute));
    for key in [-1, 0x0b00, 0x70a01, 0x100a00] {
        assert_eq!(media_key(key), None);
    }
}

#[test]
fn one_press_has_one_start_even_when_button_state_and_count_arrive_apart() {
    for samples in [
        [(7, true), (7, false), (8, false), (8, false)],
        [(8, false), (8, true), (8, false), (8, false)],
        [(8, true), (8, false), (8, true), (8, false)],
        [(8, true), (8, true), (8, true), (8, false)],
    ] {
        let mut button = Button::new(7);
        let mut last = false;
        let mut starts = 0;
        for (count, held) in samples {
            let down = button.sample(count, held);
            starts += usize::from(down && !last);
            last = down;
        }
        assert_eq!(starts, 1);
    }
}

#[test]
fn fast_second_press_gets_a_release_even_if_both_polls_saw_a_held_button() {
    let mut button = Button::new(7);
    assert!(button.sample(8, true));
    assert!(button.sample(8, true));
    assert!(!button.sample(9, true));
    assert!(button.sample(9, false));
    assert!(!button.sample(9, false));
}

#[test]
fn popup_menu_layer_and_bounds_match_context_menus() {
    assert!(is_popup_menu_layer(kCGPopUpMenuWindowLevel));
    assert!(is_popup_menu_layer(kCGPopUpMenuWindowLevel + 1));
    assert!(!is_popup_menu_layer(0));
    assert!(!is_popup_menu_layer(24));
    assert!(!is_popup_menu_layer(LEVEL as i32));

    assert!(is_popup_menu_bounds(100.0, 200.0, 220.0, 320.0, dvec2(150.0, 250.0)));
    assert!(!is_popup_menu_bounds(100.0, 200.0, 220.0, 320.0, dvec2(90.0, 250.0)));
    // Tiny helpers and fullscreen overlays are ignored.
    assert!(!is_popup_menu_bounds(100.0, 200.0, 12.0, 12.0, dvec2(105.0, 205.0)));
    assert!(!is_popup_menu_bounds(0.0, 0.0, 1440.0, 900.0, dvec2(500.0, 400.0)));
    let cocoa = cg_to_cocoa(dvec2(320.0, 240.0), 1440.0);
    assert_eq!((cocoa.x, cocoa.y), (320.0, 1200.0));

    // Exercise the live CoreGraphics window list query safely against an off-screen point,
    // and verify that `kCGWindowLayer` / `kCGWindowBounds` actually decode from system windows.
    assert!(!over_menu(dvec2(-10_000.0, -10_000.0)));
    let options = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    if let Some(list) = CGWindowListCopyWindowInfo(options, kCGNullWindowID) {
        if list.count() > 0 {

        let mut decoded = 0;
        for i in 0..list.count() {
            let dict_ptr = unsafe { list.value_at_index(i) };
            if dict_ptr.is_null() {
                continue;
            }
            let dict: &CFDictionary = unsafe { &*dict_ptr.cast() };
            let layer = unsafe {
                let ptr = dict.value(ptr::from_ref(kCGWindowLayer).cast());
                (!ptr.is_null()).then(|| &*ptr.cast::<CFNumber>()).and_then(CFNumber::as_i32)
            };
            let bounds = unsafe {
                let ptr = dict.value(ptr::from_ref(kCGWindowBounds).cast());
                if ptr.is_null() {
                    None
                } else {
                    let mut rect = CGRect::default();
                    let bounds_dict: &CFDictionary = &*ptr.cast();
                    CGRectMakeWithDictionaryRepresentation(Some(bounds_dict), &mut rect).then_some(rect)
                }
            };
            if layer.is_some() && bounds.is_some() {
                decoded += 1;
            }
        }
        assert!(decoded > 0, "expected to decode at least one CoreGraphics window entry");
        }
    }
}

#[test]
fn launch_agent_plist_escapes_xml_and_sets_interactive_run_at_load() {
    let plist = render_launch_agent_plist("/Applications/Paw & <Cursor>.app/Contents/MacOS/cat-cursor");
    assert!(plist.contains("<string>local.pawcursor</string>"));
    assert!(plist.contains("<string>/Applications/Paw &amp; &lt;Cursor&gt;.app/Contents/MacOS/cat-cursor</string>"));
    assert!(plist.contains("<key>RunAtLoad</key>\n  <true/>"));
    assert!(plist.contains("<key>ProcessType</key>\n  <string>Interactive</string>"));
}

#[test]
fn fullscreen_rect_checks_distinguish_fullscreen_from_maximized_windows() {
    use objc2_core_foundation::CGSize;
    let display = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: 1512.0, height: 982.0 } };
    let full = display;
    let below_notch = CGRect { origin: CGPoint { x: 0.0, y: 38.0 }, size: CGSize { width: 1512.0, height: 944.0 } };
    let normal = CGRect { origin: CGPoint { x: 0.0, y: 38.0 }, size: CGSize { width: 1512.0, height: 870.0 } };
    let menubar = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: 1512.0, height: 37.0 } };

    assert!(covers_display(full, display));
    assert!(!covers_display(below_notch, display));
    assert!(covers_below_notch(below_notch, display));
    assert!(!covers_below_notch(normal, display));
    assert!(is_menubar_on_display(menubar, display));
    assert!(is_fullscreen_candidate_layer(0));
    assert!(is_fullscreen_candidate_layer(1000));
    // Dock (20), Menubar (24), Desktop (< 0), and our own overlay (2001) are never fullscreen apps.
    assert!(!is_fullscreen_candidate_layer(20));
    assert!(!is_fullscreen_candidate_layer(24));
    assert!(!is_fullscreen_candidate_layer(-1));
    assert!(!is_fullscreen_candidate_layer(LEVEL as i32));
}
