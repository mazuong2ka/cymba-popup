//! Case openings reach GTK independently of the throttled main window.
//! One card at a time, with a fresh lifetime only for a new opening.
mod film;
mod render;
mod turn;
mod window;
mod x11;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use bluer::Address;
use gtk::prelude::*;
use gtk::{gio, glib};
use tokio::sync::watch;

use crate::podstate::{Coordinator, DataSource, Snapshot, age, lid::Opening};
use crate::presence::Presence;
use crate::settings::Saver;

const WIDTH: i32 = 384;
const HEIGHT: i32 = 312;
const PAD: i32 = 28;
/// The close button's center, from the card's top and right edges.
const CLOSE_INSET: i32 = 33;
const CLOSE_RADIUS: f64 = 15.0;
/// Between the card and the bottom of the work area.
const MARGIN: i32 = 14;
/// Long enough for a film's whole turn, six seconds.
const DISMISS: Duration = Duration::from_millis(6500);
const NOTIFICATION: &str = "case-popup";

#[derive(Clone, PartialEq, Eq)]
struct Card {
    /// The model, as its product id.
    product: u16,
    title: String,
    connected: bool,
    levels: [Option<u8>; 3],
}

impl Card {
    fn read(opening: Opening, snapshot: &Snapshot) -> Self {
        let mac = opening.mac;
        let mut levels = opening.levels;
        let connected = snapshot.is_attached(mac) || snapshot.is_connected(mac);
        if let Some(state) = snapshot.states.get(&mac)
            && state.source == DataSource::Aap
            && !state.restored
            && snapshot.is_connected(mac)
        {
            // An AAP part can be unavailable while the opening advertisement
            // itself carries an exact reading for it.
            levels = [
                state.left_battery.or(levels[0]),
                state.right_battery.or(levels[1]),
                state.case_battery.or(levels[2]),
            ];
        }
        Self {
            product: opening.model.product_id,
            title: opening.model.model_name(),
            connected,
            levels,
        }
    }

    fn notification(&self) -> gio::Notification {
        let note = gio::Notification::new(&self.title);
        let status = if self.connected {
            "Connected"
        } else {
            "Case open"
        };
        let [left, right, case] = self
            .levels
            .map(|v| v.map_or_else(|| "—".into(), |n| format!("{n}%")));
        note.set_body(Some(&format!(
            "{status}\nLeft {left}    Right {right}    Case {case}"
        )));
        note
    }
}

struct Popup {
    app: Option<gio::Application>,
    demo: Option<glib::MainLoop>,
    visible: watch::Sender<Option<Address>>,
    window: RefCell<Option<window::Native>>,
    card: RefCell<Option<Card>>,
    timer: RefCell<Option<glib::SourceId>>,
    hover: Cell<bool>,
    exiting: Cell<bool>,
    first_draw: Cell<Option<Instant>>,
}

impl Popup {
    fn new(app: Option<gio::Application>, demo: Option<glib::MainLoop>) -> Rc<Self> {
        Rc::new(Self {
            app,
            demo,
            visible: watch::Sender::new(None),
            window: RefCell::default(),
            card: RefCell::default(),
            timer: RefCell::default(),
            hover: Cell::new(false),
            exiting: Cell::new(false),
            first_draw: Cell::new(None),
        })
    }

    fn show(self: &Rc<Self>, card: Card, started: Instant, mac: Option<Address>) {
        self.cancel_timer();
        self.exiting.set(false);
        self.hover.set(false);
        self.first_draw.set(Some(started));
        self.visible.send_replace(mac);
        let product = card.product;
        let before = self.card.replace(Some(card));
        // The artwork is the model's.
        if before.is_some_and(|old| old.product != product)
            && let Some(win) = self.window.take()
        {
            win.destroy();
        }
        if self.window.borrow().is_none() && (x11::supported() || self.demo.is_some()) {
            self.window.replace(window::Native::new(self));
        }
        if let Some(win) = self.window.borrow().as_ref() {
            win.enter(self);
        } else {
            self.redraw();
        }
        self.timeout(DISMISS);
    }

    fn update(&self, next: Card) {
        if !self.exiting.get() && self.card.borrow().as_ref().is_some_and(|old| *old != next) {
            self.card.replace(Some(next));
            self.redraw();
        }
    }

    fn redraw(&self) {
        if let Some(win) = self.window.borrow().as_ref() {
            win.redraw();
        } else if let (Some(app), Some(card)) = (&self.app, self.card.borrow().as_ref()) {
            app.send_notification(Some(NOTIFICATION), &card.notification());
        }
    }

    fn timeout(self: &Rc<Self>, after: Duration) {
        self.cancel_timer();
        let weak = Rc::downgrade(self);
        self.timer
            .replace(Some(glib::timeout_add_local_once(after, move || {
                if let Some(popup) = weak.upgrade() {
                    popup.timer.take();
                    popup.dismiss();
                }
            })));
    }

    fn cancel_timer(&self) {
        if let Some(timer) = self.timer.take() {
            timer.remove();
        }
    }

    fn dismiss(self: &Rc<Self>) {
        if self.card.borrow().is_none() || self.exiting.replace(true) {
            return;
        }
        self.cancel_timer();
        if self
            .window
            .borrow()
            .as_ref()
            .is_some_and(|win| win.exit(self))
        {
            return;
        }
        self.hide();
    }

    fn hide(&self) {
        if self.card.take().is_none() {
            return;
        }
        self.cancel_timer();
        self.first_draw.set(None);
        self.visible.send_replace(None);
        if let Some(win) = self.window.take() {
            win.destroy();
        } else if let Some(app) = &self.app {
            app.withdraw_notification(NOTIFICATION);
        }
        if let Some(demo) = &self.demo {
            demo.quit();
        }
    }
}

/// The receiver lets Nearby defer its Connect offer while this card occupies
/// the same corner. No BLE listener, thread or idle clock of our own.
pub fn install(
    app: &impl IsA<gio::Application>,
    coordinator: &Coordinator,
    settings: Saver,
    mut presence: watch::Receiver<Presence>,
) -> watch::Receiver<Option<Address>> {
    let app = app.clone().upcast::<gio::Application>();
    let popup = Popup::new(Some(app.clone()), None);
    let visible = popup.visible.subscribe();
    let mut lids = coordinator.lids.subscribe();
    let mut snapshots = coordinator.subscribe();
    let enabled = settings.get().case_popup;
    let switch = gio::SimpleAction::new_stateful(NOTIFICATION, None, &enabled.to_variant());
    let weak = Rc::downgrade(&popup);
    switch.connect_change_state(move |action, state| {
        let Some(on) = state.and_then(|s| s.get::<bool>()) else {
            return;
        };
        action.set_state(&on.to_variant());
        settings.change(|s| s.case_popup = on);
        if !on && let Some(p) = weak.upgrade() {
            p.hide();
        }
    });
    app.add_action(&switch);
    let weak = Rc::downgrade(&popup);
    app.connect_shutdown(move |_| {
        if let Some(p) = weak.upgrade() {
            p.hide();
        }
    });
    glib::spawn_future_local(async move {
        let mut last = None;
        loop {
            let showing = popup.card.borrow().is_some();
            let changed = tokio::select! {
                changed = lids.changed() => changed,
                changed = snapshots.changed(), if showing => changed,
                changed = presence.changed() => changed,
            };
            if changed.is_err() {
                break;
            }
            let opening = lids.borrow_and_update().active;
            let here = *presence.borrow_and_update();
            let Some(opening) = opening else {
                popup.dismiss();
                continue;
            };
            let new = last != Some(opening.started);
            last = Some(opening.started);
            if !here.at_desktop
                || here.resumes.slept.is_some_and(|s| opening.received <= s)
                || switch.state().and_then(|s| s.get::<bool>()) != Some(true)
            {
                popup.hide();
                continue;
            }
            if new {
                let Some(elapsed) = age(opening.received, SystemTime::now())
                    .filter(|d| *d < Duration::from_secs(2))
                else {
                    popup.hide();
                    continue;
                };
                tracing::debug!(target: "case_popup", signal_to_gtk_us = elapsed.as_micros() as u64,
                    state_to_gtk_us = opening.started.elapsed().as_micros() as u64, "live case opening");
                let card = Card::read(opening, &snapshots.borrow_and_update());
                popup.show(card, opening.started, Some(opening.mac));
            } else if showing {
                let card = Card::read(opening, &snapshots.borrow_and_update());
                popup.update(card);
            }
            // Yield under a flood, without a repeating timer or delaying an edge.
            if lids.has_changed().unwrap_or(false)
                || (showing && snapshots.has_changed().unwrap_or(false))
            {
                glib::timeout_future(Duration::ZERO).await;
            }
        }
        popup.hide();
    });
    visible
}

/// A standalone invocation of the same renderer, before startup, without
/// a coordinator, session registration, settings, Bluetooth or a runtime.
pub fn demo() -> glib::ExitCode {
    if adw::init().is_err() {
        eprintln!("The popup demo needs a graphical session.");
        return glib::ExitCode::FAILURE;
    }
    super::register_resources();
    let main = glib::MainLoop::new(None, false);
    let popup = Popup::new(None, Some(main.clone()));
    let mut card = Card {
        product: 0x2027,
        title: "AirPods Pro 3".into(),
        connected: false,
        levels: [Some(90), Some(80), Some(60)],
    };
    popup.show(card.clone(), Instant::now(), None);
    let weak = Rc::downgrade(&popup);
    glib::timeout_add_local_once(Duration::from_millis(2300), move || {
        if let Some(p) = weak.upgrade() {
            card.connected = true;
            card.levels = [Some(86), Some(88), Some(60)];
            p.update(card);
        }
    });
    main.run();
    glib::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::podstate::{Identity, PodState};
    #[test]
    fn phone_then_local_connection_updates_one_card_and_prefers_aap_per_part() {
        let mac = Address::new([1; 6]);
        let opening = Opening {
            mac,
            model: Identity {
                product_id: 0x2027,
                color: 0,
            },
            levels: [Some(98), Some(96), Some(84)],
            started: Instant::now(),
            received: SystemTime::now(),
        };
        let mut snapshot = Snapshot::default();
        let mut phone = PodState::empty(DataSource::Ble);
        phone.connection_state = Some(0x05);
        phone.last_host = Some([1, 2, 3]);
        phone.restored = true;
        phone.case_battery = Some(13);
        snapshot.states.insert(mac, phone);
        let card = Card::read(opening, &snapshot);
        assert!(!card.connected);
        assert_eq!(card.title, "AirPods Pro 3");
        assert_eq!(card.levels, opening.levels);
        snapshot.attached.insert(mac);
        assert!(Card::read(opening, &snapshot).connected);
        let mut aap = PodState::empty(DataSource::Aap);
        aap.left_battery = Some(0);
        aap.right_battery = Some(100);
        snapshot.states.insert(mac, aap);
        snapshot.connected_macs.push(mac);
        let linked = Card::read(opening, &snapshot);
        assert!(linked.connected);
        assert_eq!(linked.levels, [Some(0), Some(100), Some(84)]);
        snapshot.connected_macs.clear();
        snapshot.attached.clear();
        assert_eq!(Card::read(opening, &snapshot).levels, opening.levels);
    }
}
