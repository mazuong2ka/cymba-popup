//! The card's window and its motion. The card is drawn once, but for
//! the artwork as it turns, and the window moved, by a timer of its own: on X11 GTK's frame clock was measured at 60
//! frames a second on a 144 Hz display, with frame sync on as well as off.

use super::{
    CLOSE_INSET, CLOSE_RADIUS, HEIGHT, MARGIN, PAD, Popup, WIDTH, film::Film, render, turn::Turn,
    x11,
};
use gtk::cairo::{Context, Error, Format, ImageSurface};
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::f64::consts::TAU;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// From the card's place to where not even its shadow shows.
const TRAVEL: f64 = (PAD + HEIGHT + MARGIN) as f64;
/// Between moves: under half a frame at 144 Hz, so that each frame finds the
/// window close to where it belongs.
const MOVE_EVERY: Duration = Duration::from_millis(3);
/// The card waits below the screen for its first drawing, but no longer.
const DRAW_LIMIT: Duration = Duration::from_millis(250);
/// The springs' periods in seconds: shorter is stiffer.
const ENTER: f64 = 0.5;
const EXIT: f64 = 0.42;
/// The longest step one move takes: a stall holds the card up rather than
/// making it jump.
const MAX_STEP: f64 = 1.0 / 30.0;

/// A critically damped spring: it never overshoots, and a new target takes
/// over the speed the card has.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spring {
    /// Below the card's place, in logical pixels.
    offset: f64,
    /// In pixels per second.
    speed: f64,
}

impl Spring {
    const AWAY: Self = Self {
        offset: TRAVEL,
        speed: 0.0,
    };

    /// The exact solution after `dt`, so the pace of the moves changes nothing.
    fn step(self, target: f64, period: f64, dt: f64) -> Self {
        let rate = TAU / period;
        let from = self.offset - target;
        let slope = self.speed + rate * from;
        let decay = (-rate * dt).exp();
        Self {
            offset: target + (from + slope * dt) * decay,
            speed: (slope - rate * (from + slope * dt)) * decay,
        }
    }

    fn settled(self, target: f64) -> bool {
        (self.offset - target).abs() < 0.1 && self.speed.abs() < 5.0
    }
}

/// What turns on the card: the user's film of the pair, else the models.
#[derive(Clone)]
enum Artwork {
    Film(Rc<Film>),
    Models(Rc<Turn>),
}

impl Artwork {
    fn new(product: u16, area: &gtk::DrawingArea) -> Self {
        Film::open(product).map_or_else(|| Self::Models(Turn::new(area)), Self::Film)
    }

    fn start(&self, area: &gtk::DrawingArea) {
        match self {
            Self::Film(film) => film.start(area),
            Self::Models(turn) => turn.start(area),
        }
    }

    fn hide(&self, hidden: bool) {
        match self {
            Self::Film(film) => film.hidden.set(hidden),
            Self::Models(turn) => turn.hidden.set(hidden),
        }
    }

    fn columns(&self) -> &'static render::Columns {
        match self {
            Self::Film(_) => &render::FILM,
            Self::Models(_) => &render::MODELS,
        }
    }

    fn draw(&self, cr: &Context) -> Result<(), Error> {
        match self {
            Self::Film(film) => film.draw(cr, render::middle()),
            Self::Models(turn) => turn.draw(cr, render::artwork()),
        }
    }
}

/// The card without its artwork, kept while that turns on it.
type Base = Rc<RefCell<Option<(i32, ImageSurface)>>>;

fn paint(
    cr: &Context,
    base: &Base,
    artwork: &Artwork,
    scale: i32,
    popup: &Popup,
) -> Result<(), Error> {
    let mut base = base.borrow_mut();
    if base.as_ref().is_none_or(|(drawn, _)| *drawn != scale) {
        let (width, height) = (WIDTH + 2 * PAD, HEIGHT + 2 * PAD);
        let surface = ImageSurface::create(Format::ARgb32, width * scale, height * scale)?;
        surface.set_device_scale(f64::from(scale), f64::from(scale));
        if let Some(card) = popup.card.borrow().as_ref() {
            let cr = Context::new(&surface)?;
            render::draw(
                &cr,
                &card.title,
                card.levels,
                artwork.columns(),
                popup.hover.get(),
            );
        }
        *base = Some((scale, surface));
    }
    if let Some((_, surface)) = base.as_ref() {
        cr.set_source_surface(surface, 0.0, 0.0)?;
        cr.paint()?;
    }
    artwork.draw(cr)
}

pub(super) struct Native {
    window: gtk::Window,
    area: gtk::DrawingArea,
    position: Option<x11::Position>,
    base: Base,
    artwork: Artwork,
    spring: Cell<Spring>,
    timer: RefCell<Option<glib::SourceId>>,
}

impl Native {
    pub fn new(popup: &Rc<Popup>) -> Option<Self> {
        let area = gtk::DrawingArea::builder()
            .content_width(WIDTH + 2 * PAD)
            .content_height(HEIGHT + 2 * PAD)
            .build();
        let window = gtk::Window::builder()
            .title("Cymba • AirPods")
            .decorated(false)
            .focusable(false)
            .resizable(false)
            .child(&area)
            .build();
        window.set_widget_name("cymba-case-popup");
        let css = gtk::CssProvider::new();
        css.load_from_data("window#cymba-case-popup { background: transparent; border: none; box-shadow: none; padding: 0; margin: 0; }");
        window
            .style_context()
            .add_provider(&css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 10);
        let position = x11::Position::prepare(&window);
        if position.is_none() && popup.demo.is_none() {
            window.destroy();
            return None;
        }

        let base = Base::default();
        let product = popup.card.borrow().as_ref().map_or(0, |card| card.product);
        let artwork = Artwork::new(product, &area);
        let weak = Rc::downgrade(popup);
        let (card, drawn) = (base.clone(), artwork.clone());
        area.set_draw_func(move |area, cr, _, _| {
            let Some(p) = weak.upgrade() else { return };
            if let Err(error) = paint(cr, &card, &drawn, area.scale_factor(), &p) {
                tracing::warn!(%error, "Could not paint AirPods popup");
            }
            if let Some(start) = p.first_draw.take() {
                tracing::debug!(target: "case_popup", state_to_draw_us = start.elapsed().as_micros() as u64,
                    demo = p.demo.is_some(), "first Cairo draw");
            }
        });
        let click = gtk::GestureClick::new();
        click.set_button(0);
        let weak = Rc::downgrade(popup);
        click.connect_pressed(move |gesture, _, x, y| {
            let Some(p) = weak.upgrade() else { return };
            if p.exiting.get() {
                return;
            }
            let distance =
                (x - f64::from(PAD + WIDTH - CLOSE_INSET)).hypot(y - f64::from(PAD + CLOSE_INSET));
            if gesture.current_button() == 1
                && distance > CLOSE_RADIUS + 2.
                && let Some(app) = &p.app
            {
                app.activate();
            }
            p.dismiss();
        });
        area.add_controller(click);
        let pointer = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(popup);
        pointer.connect_contains_pointer_notify(move |pointer| {
            let Some(p) = weak.upgrade() else { return };
            let hot = pointer.contains_pointer();
            if !p.exiting.get() && p.card.borrow().is_some() && p.hover.replace(hot) != hot {
                p.redraw();
                p.timeout(Duration::from_millis(if hot { 12500 } else { 2500 }));
            }
        });
        area.add_controller(pointer);
        let weak = Rc::downgrade(popup);
        window.connect_close_request(move |_| {
            if let Some(p) = weak.upgrade() {
                p.dismiss();
            }
            glib::Propagation::Stop
        });
        Some(Self {
            window,
            area,
            position,
            base,
            artwork,
            spring: Cell::new(Spring::AWAY),
            timer: RefCell::default(),
        })
    }

    /// Starts from where the card is, so one that was leaving turns back.
    pub fn enter(&self, popup: &Rc<Popup>) {
        self.redraw();
        self.artwork.start(&self.area);
        if !self.animate(popup, false) {
            self.place(Spring {
                offset: 0.0,
                speed: 0.0,
            });
        }
        self.window.set_visible(true);
        if let Some(position) = &self.position {
            position.mapped();
        }
    }

    pub fn exit(&self, popup: &Rc<Popup>) -> bool {
        self.animate(popup, true)
    }

    /// Draws the card anew, after a change to what it shows.
    pub fn redraw(&self) {
        self.base.take();
        self.area.queue_draw();
    }

    fn place(&self, spring: Spring) {
        self.spring.set(spring);
        // A window drawn while it is off the screen waits a second for each
        // frame, and the main loop with it.
        self.artwork.hide(spring.offset > TRAVEL * 0.7);
        if let Some(position) = &self.position {
            position.move_by(spring.offset);
            if position.above_panel {
                // Nothing hides the window there, so it fades instead.
                let shown = 1.0 - spring.offset / TRAVEL;
                self.window.set_opacity((shown * 5.0).clamp(0.0, 1.0));
            }
        }
    }

    fn stop(&self) {
        if let Some(timer) = self.timer.take() {
            timer.remove();
        }
    }

    /// Whether the card moves at all: not without a position to move, nor
    /// with the desktop's animations off.
    fn animate(&self, popup: &Rc<Popup>, leaving: bool) -> bool {
        self.stop();
        if self.position.is_none() || !self.window.settings().is_gtk_enable_animations() {
            return false;
        }
        let (target, period) = if leaving {
            (TRAVEL, EXIT)
        } else {
            (0.0, ENTER)
        };
        self.place(self.spring.get());
        let began = Instant::now();
        let last = Cell::new(began);
        let weak = Rc::downgrade(popup);
        let timer = glib::timeout_add_local(MOVE_EVERY, move || {
            let Some(p) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let now = Instant::now();
            let passed = now - last.replace(now);
            if !leaving && p.first_draw.get().is_some() && now - began < DRAW_LIMIT {
                return glib::ControlFlow::Continue;
            }
            tracing::trace!(target: "case_popup", leaving, move_us = passed.as_micros() as u64, "animation");
            {
                let borrowed = p.window.borrow();
                let Some(win) = borrowed.as_ref() else {
                    return glib::ControlFlow::Break;
                };
                let dt = passed.as_secs_f64().min(MAX_STEP);
                let next = win.spring.get().step(target, period, dt);
                if !next.settled(target) {
                    win.place(next);
                    return glib::ControlFlow::Continue;
                }
                win.place(Spring {
                    offset: target,
                    speed: 0.0,
                });
                win.timer.take();
            }
            if leaving {
                p.hide();
            }
            glib::ControlFlow::Break
        });
        self.timer.replace(Some(timer));
        true
    }

    pub fn destroy(self) {
        self.stop();
        self.window.destroy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(mut spring: Spring, target: f64, period: f64, rate: u32, seconds: f64) -> Vec<Spring> {
        let steps = (seconds * f64::from(rate)).round() as u32;
        (0..steps)
            .map(|_| {
                spring = spring.step(target, period, 1.0 / f64::from(rate));
                spring
            })
            .collect()
    }

    #[test]
    fn the_card_rises_without_a_bounce_and_comes_to_rest() {
        let path = run(Spring::AWAY, 0.0, ENTER, 60, 1.2);
        assert!(path.is_sorted_by(|a, b| a.offset > b.offset));
        assert!(path.iter().all(|s| s.offset > 0.0));
        assert!(path.last().unwrap().settled(0.0));
    }

    #[test]
    fn the_path_is_the_same_at_any_pace() {
        let slow = run(Spring::AWAY, 0.0, ENTER, 60, 0.2);
        let fast = run(Spring::AWAY, 0.0, ENTER, 240, 0.2);
        let (slow, fast) = (slow.last().unwrap(), fast.last().unwrap());
        assert!((slow.offset - fast.offset).abs() < 1e-6);
        assert!((slow.speed - fast.speed).abs() < 1e-6);
    }

    #[test]
    fn a_card_dismissed_on_its_way_up_slows_before_it_turns() {
        let rising = *run(Spring::AWAY, 0.0, ENTER, 60, 0.1).last().unwrap();
        assert!(rising.speed < 0.0);
        let path = run(rising, TRAVEL, EXIT, 1000, 1.2);
        assert!(path[0].offset < rising.offset, "still rising at first");
        assert!(path.last().unwrap().settled(TRAVEL));
    }
}
