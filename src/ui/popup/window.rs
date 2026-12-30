//! Native MayPods geometry and motion. GTK caches the DrawingArea's render
//! node while the frame clock moves the window and fades its opacity.

use super::{HEIGHT, PAD, Popup, WIDTH, render, x11};
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

const ENTER: Duration = Duration::from_millis(430);
const EXIT: Duration = Duration::from_millis(230);

fn motion(progress: f64, leaving: bool) -> (f64, f64) {
    let u = progress.clamp(0., 1.);
    if leaving {
        (u * u * 104., 1. - u * u * (3. - 2. * u))
    } else {
        (
            137. * (1. - u).powi(3) * (1. - 2.23 * u),
            1. - (1. - (u * 1.8).min(1.)).powi(3),
        )
    }
}

pub(super) struct Native {
    window: gtk::Window,
    pub area: gtk::DrawingArea,
    position: Option<x11::Position>,
    tick: RefCell<Option<gtk::TickCallbackId>>,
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

        let weak = Rc::downgrade(popup);
        area.set_draw_func(move |_, cr, _, _| {
            let Some(p) = weak.upgrade() else { return };
            if let Some(card) = p.card.borrow().as_ref() {
                render::draw(cr, &card.title, card.connected, card.levels, p.hover.get());
                if let Some(start) = p.first_draw.take() {
                    tracing::debug!(target: "case_popup", state_to_draw_us = start.elapsed().as_micros() as u64,
                        demo = p.demo.is_some(), "first Cairo draw");
                }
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
            let distance = (x - f64::from(PAD + WIDTH - 23)).hypot(y - f64::from(PAD + 23));
            if gesture.current_button() == 1
                && distance > 14.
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
            tick: RefCell::default(),
        })
    }

    pub fn enter(&self, popup: &Rc<Popup>) {
        self.area.queue_draw();
        if !self.animate(popup, false) {
            self.apply(0., 1.);
        }
        self.window.set_visible(true);
        if let Some(position) = &self.position {
            position.mapped();
        }
    }

    pub fn exit(&self, popup: &Rc<Popup>) -> bool {
        self.animate(popup, true)
    }

    fn apply(&self, dx: f64, opacity: f64) {
        self.window.set_opacity(opacity);
        if let Some(position) = &self.position {
            position.move_by(dx);
        }
    }

    fn stop(&self) {
        if let Some(tick) = self.tick.take() {
            tick.remove();
        }
    }

    fn animate(&self, popup: &Rc<Popup>, leaving: bool) -> bool {
        self.stop();
        if !self.window.settings().is_gtk_enable_animations() {
            return false;
        }
        let duration = if leaving { EXIT } else { ENTER };
        if !leaving {
            self.apply(137., 0.01);
        }
        let start = Instant::now();
        let weak = Rc::downgrade(popup);
        let tick = self.window.add_tick_callback(move |_, _| {
            let Some(p) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let elapsed = start.elapsed();
            tracing::trace!(target: "case_popup", leaving, frame_us = elapsed.as_micros() as u64, "animation");
            let u = elapsed.as_secs_f64() / duration.as_secs_f64();
            let (dx, opacity) = motion(u, leaving);
            {
                let borrowed = p.window.borrow();
                let Some(win) = borrowed.as_ref() else {
                    return glib::ControlFlow::Break;
                };
                win.apply(dx, opacity);
                if u < 1. {
                    return glib::ControlFlow::Continue;
                }
                win.tick.take();
            }
            if leaving {
                p.hide();
            }
            glib::ControlFlow::Break
        });
        self.tick.replace(Some(tick));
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

    #[test]
    fn prototype_motion_overshoots_then_settles_and_fades_out() {
        assert_eq!(motion(0., false), (137., 0.));
        assert_eq!(motion(0.59, false).0.round(), -3.);
        assert_eq!(motion(1., false), (0., 1.));
        assert_eq!(motion(0.5, true), (26., 0.5));
        assert_eq!(motion(1., true), (104., 0.));
    }
}
