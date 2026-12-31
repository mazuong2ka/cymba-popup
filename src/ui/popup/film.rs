//! The artwork from views the user has put on this machine, played in a loop
//! in place of the bundled models. `scripts/popup-video.py` makes them.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use async_channel::Receiver;
use gtk::cairo::{Context, Error, Filter, ImageSurface};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use super::turn::{Pixels, pixels, surface};

/// Views a second.
const RATE: f64 = 60.0;
/// A view's pixels to a logical one, and the point in it that goes to the
/// middle of the card's artwork.
const SCALE: f64 = 0.4;
const CENTER: (f64, f64) = (447.5, 159.5);
/// Views decoded ahead of the one on show.
const AHEAD: usize = 6;

fn file(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!("{:03}.png", index + 1))
}

fn read(dir: &Path, index: usize) -> Result<Pixels, glib::Error> {
    gdk::Texture::from_file(&gio::File::for_path(file(dir, index))).map(|texture| pixels(&texture))
}

/// The views from the second on, over and over, until the receiver goes or one
/// does not read.
fn play(dir: PathBuf) -> Receiver<Pixels> {
    let (sender, receiver) = async_channel::bounded(AHEAD);
    let count = (0..).take_while(|n| file(&dir, *n).exists()).count();
    let work = move || {
        for index in (0..count).cycle().skip(1) {
            match read(&dir, index) {
                Ok(view) => {
                    if sender.send_blocking(view).is_err() {
                        return;
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, index, "a view of the popup's film does not read");
                    return;
                }
            }
        }
    };
    if let Err(error) = std::thread::Builder::new()
        .name("popup-film".into())
        .spawn(work)
    {
        tracing::warn!(%error, "no thread for the popup's film");
    }
    receiver
}

pub(super) struct Film {
    dir: PathBuf,
    view: RefCell<ImageSurface>,
    playing: Cell<bool>,
    /// Whether to go on without drawing.
    pub hidden: Cell<bool>,
}

impl Film {
    /// The film for a model, if the user has one: its first view, at rest.
    pub fn open(product: u16) -> Option<Rc<Self>> {
        let dir = glib::user_data_dir().join("cymba/popup");
        Self::at(dir.join(format!("{product:04x}")))
    }

    fn at(dir: PathBuf) -> Option<Rc<Self>> {
        if !file(&dir, 0).exists() {
            return None;
        }
        let view = read(&dir, 0)
            .inspect_err(|error| tracing::warn!(%error, "the popup's film does not read"))
            .ok()?;
        Some(Rc::new(Self {
            dir,
            view: RefCell::new(surface(view).ok()?),
            playing: Cell::default(),
            hidden: Cell::default(),
        }))
    }

    /// Plays the film for as long as the card lives, unless the desktop's
    /// animations are off.
    pub fn start(self: &Rc<Self>, area: &gtk::DrawingArea) {
        if !area.settings().is_gtk_enable_animations() || self.playing.replace(true) {
            return;
        }
        let views = play(self.dir.clone());
        let began = Cell::new(None);
        let shown = Cell::new(0);
        let weak = Rc::downgrade(self);
        area.add_tick_callback(move |area, clock| {
            let Some(film) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let now = clock.frame_time();
            let start = began.get().unwrap_or(now);
            began.set(Some(start));
            let due = ((now - start) as f64 / 1e6 * RATE).round() as u64;
            let mut next = None;
            while shown.get() < due {
                let Ok(view) = views.try_recv() else { break };
                shown.set(shown.get() + 1);
                next = Some(view);
            }
            tracing::trace!(target: "case_popup", now, due, shown = shown.get(), "film");
            if let Some(view) = next.and_then(|view| surface(view).ok()) {
                film.view.replace(view);
                if !film.hidden.get() {
                    area.queue_draw();
                }
            }
            glib::ControlFlow::Continue
        });
    }

    /// Draws the view on show, its middle at the point.
    pub fn draw(&self, cr: &Context, (x, y): (f64, f64)) -> Result<(), Error> {
        cr.save()?;
        cr.translate(x, y);
        cr.scale(SCALE, SCALE);
        cr.set_source_surface(&*self.view.borrow(), -CENTER.0, -CENTER.1)?;
        cr.source().set_filter(Filter::Good);
        cr.paint()?;
        cr.restore()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_starts_at_its_first_view_and_goes_round() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Film::at(dir.path().into()).is_none());
        for (index, grey) in [10, 20, 30].into_iter().enumerate() {
            let bytes = glib::Bytes::from_owned([grey, grey, grey, 255].repeat(4));
            gdk::MemoryTexture::new(2, 2, gdk::MemoryFormat::R8g8b8a8, &bytes, 8)
                .save_to_png(file(dir.path(), index))
                .unwrap();
        }
        let film = Film::at(dir.path().into()).unwrap();
        let first = film
            .view
            .replace(surface(read(dir.path(), 1).unwrap()).unwrap());
        assert_eq!(first.take_data().unwrap()[0], 10);
        let views = play(dir.path().into());
        let greys: Vec<u8> = (0..5)
            .map(|_| views.recv_blocking().unwrap().data[0])
            .collect();
        assert_eq!(greys, [20, 30, 10, 20, 30]);
    }
}
