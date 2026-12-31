//! The one turn the pods and the case make as the card comes up: a sheet of
//! rendered views of each, the right pod the left one mirrored. `assets/pod`
//! has the models and how the sheets are made from them.

use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;

use gtk::cairo::{Context, Error, Filter, Format, ImageSurface, Operator};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};

/// A sheet's views in order, a full turn from the front, row by row.
const COLUMNS: usize = 12;
const VIEWS: usize = 120;
/// The sheets have two pixels to a logical one.
const SCALE: f64 = 0.5;
/// How long the turn takes, in seconds.
const LENGTH: f64 = 2.8;
/// The longest step one frame takes, so that a slow one does not skip views.
const MAX_STEP: f64 = 0.05;

struct Model {
    still: &'static str,
    turn: &'static str,
    /// A view's size in the sheet.
    view: (i32, i32),
}

const MODELS: [Model; 2] = [
    Model {
        still: "pod_still.png",
        turn: "pod_turn.png",
        view: (224, 224),
    },
    Model {
        still: "case_still.png",
        turn: "case_turn.png",
        view: (280, 256),
    },
];
/// The model of each piece of the artwork, and whether it is mirrored.
const PIECES: [(usize, bool); 3] = [(0, false), (0, true), (1, false)];

pub(super) struct Pixels {
    pub data: Vec<u8>,
    size: (i32, i32),
}

fn decode(name: &str) -> Pixels {
    pixels(&gdk::Texture::from_resource(&format!(
        "{}/{name}",
        crate::APP_PATH
    )))
}

/// An image in Cairo's pixel format, which is GDK's download format.
pub(super) fn pixels(texture: &gdk::Texture) -> Pixels {
    let size = (texture.width(), texture.height());
    let stride = size.0 as usize * 4;
    let mut data = vec![0; stride * size.1 as usize];
    texture.download(&mut data, stride);
    Pixels { data, size }
}

pub(super) fn surface(Pixels { data, size }: Pixels) -> Result<ImageSurface, Error> {
    ImageSurface::create_for_data(data, Format::ARgb32, size.0, size.1, size.0 * 4)
}

/// How much of the turn is done after `seconds`: it starts and ends at rest.
fn progress(seconds: f64) -> f64 {
    let u = (seconds / LENGTH).clamp(0.0, 1.0);
    // Reaches its full speed early, while the card still rises.
    let u = u.powf(0.8);
    (1.0 - (PI * u).cos()) / 2.0
}

/// The view to show and how far it is on the way to the next.
fn view(turned: f64) -> (usize, f64) {
    let at = turned.rem_euclid(1.0) * VIEWS as f64;
    (at as usize % VIEWS, at.fract())
}

pub(super) struct Turn {
    stills: [Option<ImageSurface>; 2],
    sheets: RefCell<Option<[ImageSurface; 2]>>,
    /// Seconds into the turn. Past its end the artwork rests, facing front.
    time: Cell<f64>,
    tick: RefCell<Option<gtk::TickCallbackId>>,
    /// Whether to go on without drawing.
    pub hidden: Cell<bool>,
}

impl Turn {
    /// The front views are there at once, the sheets once threads have decoded
    /// them. The sheets go with the card, as they take some 60 MB.
    pub fn new(area: &gtk::DrawingArea) -> Rc<Self> {
        let stills = MODELS.map(|model| {
            surface(decode(model.still))
                .inspect_err(|error| tracing::warn!(%error, "no image for the popup"))
                .ok()
        });
        let turn = Rc::new(Self {
            stills,
            sheets: RefCell::default(),
            time: Cell::new(LENGTH),
            tick: RefCell::default(),
            hidden: Cell::default(),
        });
        if area.settings().is_gtk_enable_animations() {
            let (weak, area) = (Rc::downgrade(&turn), area.downgrade());
            let [pod, case] = MODELS.map(|model| gio::spawn_blocking(move || decode(model.turn)));
            glib::spawn_future_local(async move {
                let (Ok(pod), Ok(case)) = (pod.await, case.await) else {
                    return;
                };
                if let (Some(turn), Some(area)) = (weak.upgrade(), area.upgrade())
                    && let (Ok(pod), Ok(case)) = (surface(pod), surface(case))
                {
                    turn.sheets.replace(Some([pod, case]));
                    turn.start(&area);
                }
            });
        }
        turn
    }

    /// Turns the artwork once from the front, if the sheets are there yet.
    pub fn start(self: &Rc<Self>, area: &gtk::DrawingArea) {
        if self.sheets.borrow().is_none() {
            return;
        }
        self.time.set(0.0);
        if self.tick.borrow().is_some() {
            return;
        }
        let last = Cell::new(None);
        let weak = Rc::downgrade(self);
        let tick = area.add_tick_callback(move |area, clock| {
            let Some(turn) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let now = clock.frame_time();
            let passed = last.replace(Some(now)).map_or(0, |before| now - before);
            let time = turn.time.get() + (passed as f64 / 1e6).clamp(0.0, MAX_STEP);
            turn.time.set(time);
            if !turn.hidden.get() {
                area.queue_draw();
            }
            if time < LENGTH {
                return glib::ControlFlow::Continue;
            }
            turn.tick.take();
            glib::ControlFlow::Break
        });
        self.tick.replace(Some(tick));
    }

    /// Draws the pods and the case, their centers at the points.
    pub fn draw(&self, cr: &Context, centers: [(f64, f64); 3]) -> Result<(), Error> {
        let sheets = self.sheets.borrow();
        let sheets = sheets.as_ref().filter(|_| self.time.get() < LENGTH);
        for ((x, y), (model, mirrored)) in centers.into_iter().zip(PIECES) {
            let size = MODELS[model].view;
            cr.save()?;
            cr.translate(x, y);
            cr.scale(if mirrored { -SCALE } else { SCALE }, SCALE);
            if let Some(sheets) = sheets {
                let (index, next) = view(progress(self.time.get()));
                blend(cr, &sheets[model], size, index, next)?;
            } else if let Some(still) = &self.stills[model] {
                paint(cr, still, size, 0, 1.0)?;
            }
            cr.restore()?;
        }
        Ok(())
    }
}

/// A view turned `next` of the way to the one after it. Weighted in a group of
/// its own, so that what both views cover stays opaque.
fn blend(
    cr: &Context,
    sheet: &ImageSurface,
    size: (i32, i32),
    index: usize,
    next: f64,
) -> Result<(), Error> {
    cr.push_group();
    cr.set_operator(Operator::Add);
    paint(cr, sheet, size, index, 1.0 - next)?;
    paint(cr, sheet, size, (index + 1) % VIEWS, next)?;
    cr.pop_group_to_source()?;
    cr.paint()
}

fn paint(
    cr: &Context,
    sheet: &ImageSurface,
    size: (i32, i32),
    index: usize,
    alpha: f64,
) -> Result<(), Error> {
    let (width, height) = (f64::from(size.0), f64::from(size.1));
    let column = (index % COLUMNS) as f64;
    let row = (index / COLUMNS) as f64;
    let (left, top) = (-width / 2.0, -height / 2.0);
    cr.save()?;
    cr.rectangle(left, top, width, height);
    cr.clip();
    cr.set_source_surface(sheet, left - column * width, top - row * height)?;
    cr.source().set_filter(Filter::Good);
    cr.paint_with_alpha(alpha)?;
    cr.restore()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_turn_goes_once_round_and_ends_facing_front() {
        assert_eq!(view(progress(0.0)), (0, 0.0));
        assert_eq!(view(progress(LENGTH)), (0, 0.0));
        let path: Vec<f64> = (0..=100)
            .map(|n| progress(LENGTH * f64::from(n) / 100.0))
            .collect();
        assert!(path.is_sorted_by(|a, b| a < b));
        assert_eq!(path[100], 1.0);
        assert_eq!(view(0.5), (60, 0.0));
    }

    /// The columns are closer to each other than two views are wide, so a view
    /// has to leave its edges free. The first is the one the artwork rests in.
    #[test]
    fn every_view_is_there_with_its_edges_free() {
        crate::ui::register_resources();
        let [left, right, case] = super::super::render::artwork().map(|(x, _)| x / SCALE);
        let reach = |width: usize, room: f64| (width as f64 / 2.0 - room).max(1.0).ceil() as usize;
        let pod_room = (right - left) / 2.0;
        for (model, room) in MODELS.iter().zip([pod_room, case - right - pod_room]) {
            let name = model.turn;
            let (sheet, still) = (decode(name), decode(model.still));
            let (width, height) = (model.view.0 as usize, model.view.1 as usize);
            let free = reach(width, room);
            assert_eq!(still.size, model.view);
            let rows = VIEWS.div_ceil(COLUMNS);
            assert_eq!(
                sheet.size,
                (model.view.0 * COLUMNS as i32, model.view.1 * rows as i32)
            );
            for index in 0..VIEWS {
                let mut opaque = 0;
                for y in 0..height {
                    let row = (index / COLUMNS * height + y) * width * COLUMNS;
                    let start = (row + index % COLUMNS * width) * 4;
                    let row = &sheet.data[start..start + width * 4];
                    if index == 0 {
                        assert_eq!(row, &still.data[y * width * 4..][..width * 4]);
                    }
                    for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
                        opaque += usize::from(pixel[3] == 255);
                        if x < free || x >= width - free || y == 0 || y == height - 1 {
                            assert_eq!(pixel[3], 0, "{name}, view {index} at {x}, {y}");
                        }
                    }
                }
                assert!(opaque > width * height / 6, "{name}, view {index}");
            }
        }
    }
}
