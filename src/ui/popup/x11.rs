//! GTK4 has no portable absolute placement for toplevels. On X11, use
//! GDK's own connection and opt this one window out of WM management
//! before it is mapped. Other backends need no X11 libraries or symbols.

// The only FFI here is to the X11 backend of GTK and its dependency Xlib.
#![allow(unsafe_code)]

use std::ffi::{c_char, c_int, c_long, c_ulong, c_void};
use std::sync::LazyLock;

use gtk::gdk::ffi::{GdkDisplay, GdkMonitor, GdkRectangle, GdkSurface};
use gtk::prelude::*;
use gtk::{cairo, gdk};

use super::{HEIGHT, MARGIN, PAD, WIDTH};

type Display = *mut c_void;
type Window = c_ulong;
type Atom = c_ulong;
type Hint = unsafe extern "C" fn(*mut GdkSurface, c_int);

// X11/Xlib.h: XSetWindowAttributes. Only override_redirect is selected.
#[repr(C)]
#[derive(Default)]
struct Attributes {
    background_pixmap: c_ulong,
    background_pixel: c_ulong,
    border_pixmap: c_ulong,
    border_pixel: c_ulong,
    bit_gravity: c_int,
    win_gravity: c_int,
    backing_store: c_int,
    backing_planes: c_ulong,
    backing_pixel: c_ulong,
    save_under: c_int,
    event_mask: c_long,
    do_not_propagate_mask: c_long,
    override_redirect: c_int,
    colormap: c_ulong,
    cursor: c_ulong,
}

struct Api {
    display: unsafe extern "C" fn(*mut GdkDisplay) -> Display,
    xid: unsafe extern "C" fn(*mut GdkSurface) -> Window,
    primary: unsafe extern "C" fn(*mut GdkDisplay) -> *mut GdkMonitor,
    workarea: unsafe extern "C" fn(*mut GdkMonitor, *mut GdkRectangle),
    atom: unsafe extern "C" fn(*mut GdkDisplay, *const c_char) -> Atom,
    skip_taskbar: Hint,
    skip_pager: Hint,
    frame_sync: Hint,
    user_time: unsafe extern "C" fn(*mut GdkSurface, u32),
    attributes: unsafe extern "C" fn(Display, Window, c_ulong, *mut Attributes) -> c_int,
    property:
        unsafe extern "C" fn(Display, Window, Atom, Atom, c_int, c_int, *const u8, c_int) -> c_int,
    move_window: unsafe extern "C" fn(Display, Window, c_int, c_int) -> c_int,
}

fn api(display: &gdk::Display) -> Option<&'static Api> {
    if display.type_().name() != "GdkX11Display" {
        return None;
    }
    static API: LazyLock<Option<Api>> = LazyLock::new(|| {
        macro_rules! symbol {
            ($name:literal) => {{
                // SAFETY: these are C strings. GTK and its dependencies stay
                // loaded for the process lifetime. Each non-null result is
                // copied into the matching C function pointer above (POSIX).
                let ptr = unsafe { libc::dlsym(libc::RTLD_DEFAULT, $name.as_ptr()) };
                if ptr.is_null() {
                    return None;
                }
                unsafe { std::mem::transmute_copy(&ptr) }
            }};
        }
        Some(Api {
            display: symbol!(c"gdk_x11_display_get_xdisplay"),
            xid: symbol!(c"gdk_x11_surface_get_xid"),
            primary: symbol!(c"gdk_x11_display_get_primary_monitor"),
            workarea: symbol!(c"gdk_x11_monitor_get_workarea"),
            atom: symbol!(c"gdk_x11_get_xatom_by_name_for_display"),
            skip_taskbar: symbol!(c"gdk_x11_surface_set_skip_taskbar_hint"),
            skip_pager: symbol!(c"gdk_x11_surface_set_skip_pager_hint"),
            frame_sync: symbol!(c"gdk_x11_surface_set_frame_sync_enabled"),
            user_time: symbol!(c"gdk_x11_surface_set_user_time"),
            attributes: symbol!(c"XChangeWindowAttributes"),
            property: symbol!(c"XChangeProperty"),
            move_window: symbol!(c"XMoveWindow"),
        })
    });
    API.as_ref()
}

pub(super) fn supported() -> bool {
    gdk::Display::default().as_ref().and_then(api).is_some()
}

pub(super) struct Position {
    surface: gdk::Surface,
    api: &'static Api,
    display: Display,
    window: Window,
    x: i32,
    y: i32,
    /// Whether the work area ends above the monitor does, at a panel.
    pub(super) above_panel: bool,
}

impl Position {
    /// Call with a hidden, undecorated window, before set_visible(true).
    pub(super) fn prepare(window: &gtk::Window) -> Option<Self> {
        let display = WidgetExt::display(window);
        let api = api(&display)?;
        WidgetExt::realize(window);
        let surface = window.surface()?;
        let gdk = display.as_ptr();
        let raw = surface.as_ptr();
        let mut area = GdkRectangle {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        };
        // SAFETY: this realized toplevel and its display are live on the
        // GTK thread. The primary monitor is borrowed from that display.
        // XChangeProperty with format 32 reads one native long per item.
        let (display, window, monitor) = unsafe {
            let monitor = (api.primary)(gdk);
            let monitor = if monitor.is_null() {
                display
                    .monitors()
                    .item(0)?
                    .downcast::<gdk::Monitor>()
                    .ok()?
            } else {
                gtk::glib::translate::from_glib_none(monitor)
            };
            (api.workarea)(monitor.as_ptr(), &mut area);
            let display = (api.display)(gdk);
            let window = (api.xid)(raw);
            const CW_OVERRIDE_REDIRECT: c_ulong = 1 << 9;
            let mut attrs = Attributes {
                override_redirect: 1,
                ..Default::default()
            };
            (api.attributes)(display, window, CW_OVERRIDE_REDIRECT, &mut attrs);
            // No window manager will acknowledge frame sync requests.
            (api.frame_sync)(raw, 0);
            (api.skip_taskbar)(raw, 1);
            (api.skip_pager)(raw, 1);
            (api.user_time)(raw, 0);
            let kind = (api.atom)(gdk, c"_NET_WM_WINDOW_TYPE".as_ptr());
            let note = (api.atom)(gdk, c"_NET_WM_WINDOW_TYPE_NOTIFICATION".as_ptr());
            const XA_ATOM: Atom = 4;
            const REPLACE: c_int = 0;
            (api.property)(
                display,
                window,
                kind,
                XA_ATOM,
                32,
                REPLACE,
                (&raw const note).cast(),
                1,
            );
            (display, window, monitor)
        };
        let bounds = monitor.geometry();
        let above_panel = area.y + area.height < bounds.y() + bounds.height();
        // Let clicks in the transparent shadow reach the window below it.
        let card = cairo::RectangleInt::new(PAD, PAD, WIDTH, HEIGHT);
        surface.set_input_region(Some(&cairo::Region::create_rectangle(&card)));
        Some(Self {
            surface,
            api,
            display,
            window,
            x: area.x + (area.width - WIDTH) / 2 - PAD,
            y: area.y + area.height - HEIGHT - MARGIN - PAD,
            above_panel,
        })
    }

    /// GTK writes its own WM_HINTS at map time. The override-redirect
    /// window takes no part in WM focus handling, even on a click.
    pub(super) fn mapped(&self) {
        const WM_HINTS: Atom = 35;
        // ICCCM 4.1.2.4, nine format-32 values, InputHint set, input false.
        let hints: [c_long; 9] = [1, 0, 0, 0, 0, 0, 0, 0, 0];
        // SAFETY: the mapped surface owns this XID. Xlib consumes the
        // nine native longs before returning on the GTK thread.
        unsafe {
            (self.api.property)(
                self.display,
                self.window,
                WM_HINTS,
                WM_HINTS,
                32,
                0,
                hints.as_ptr().cast(),
                9,
            );
        }
    }

    /// Puts the window `dy` logical pixels below its place. XMoveWindow takes
    /// device pixels. GDK's event source flushes the request.
    pub(super) fn move_by(&self, dy: f64) {
        if self.surface.is_destroyed() {
            return;
        }
        let scale = self.surface.scale_factor();
        let x = self.x * scale;
        let y = ((f64::from(self.y) + dy) * f64::from(scale)).round() as i32;
        // SAFETY: the same live GDK surface still owns this XID and keeps
        // its display alive. All calls are on its GTK thread.
        unsafe { (self.api.move_window)(self.display, self.window, x, y) };
    }
}
