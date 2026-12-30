//! A small edge detector for identified, live BLE signals. A watch can skip
//! a close and reopen, so each opening carries its own start time. No state
//! is restored from disk or keyed by a pod's rotating address.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use bluer::Address;

use super::{Identity, PodState, age};
use crate::ble::scanner::Signal;

// A missing close cannot be distinguished from an unchanged open payload.
// Allow a longer silence than the 163 s seen in the protocol notes.
const REARM: Duration = Duration::from_secs(180);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Opening {
    pub mac: Address,
    pub model: Identity,
    pub levels: [Option<u8>; 3],
    pub received: SystemTime,
    pub started: Instant,
}

struct Pair {
    latest: SystemTime,
    levels: [Option<u8>; 3],
    // A worn pod with no explicit lid must not extend this interval.
    lid: Option<(SystemTime, bool)>,
}

#[derive(Default)]
pub(crate) struct Lids {
    // At most one entry per pair identified by the coordinator.
    pairs: HashMap<Address, Pair>,
    owner: String,
    pub active: Option<Opening>,
}

impl Lids {
    /// Called before the coordinator carries a cached lid into a reading
    /// from a worn pod. Only a positive, explicit lid report can open a card.
    /// The last opening wins the one screen position.
    pub fn observe(
        &mut self,
        mac: Address,
        signal: &Signal,
        state: &PodState,
        slept: Option<SystemTime>,
        now: SystemTime,
    ) -> bool {
        let at = signal.received;
        let Some(model) = state.identity else {
            return false;
        };
        if state.restored
            || slept.is_some_and(|s| at <= s)
            || age(at, now).is_none_or(|d| d >= Duration::from_secs(2))
        {
            return false;
        }
        let old = self.active;
        if self.owner != signal.owner {
            self.owner.clone_from(&signal.owner);
            self.pairs.clear();
            self.active = None;
        }
        let levels = [state.left_battery, state.right_battery, state.case_battery];
        let pair = self.pairs.entry(mac).or_insert(Pair {
            latest: at,
            levels,
            lid: None,
        });
        // The scanner coalesces per address, so the owner's two pods may
        // arrive out of order. A newer battery-only packet must not erase
        // the other pod's only lid report. Treat a clock rollback as a reset.
        if pair.latest > now {
            pair.lid = None;
        }
        if at >= pair.latest || pair.latest > now {
            pair.latest = at;
            pair.levels = levels;
        }
        if pair.lid.is_some_and(|(t, _)| t > at) {
            return false;
        }
        let levels = pair.levels;
        let still_open = pair.lid.is_some_and(|(last, open)| {
            open && slept.is_none_or(|s| last > s) && age(last, at).is_some_and(|d| d < REARM)
        });
        if state.lid_open == Some(true) && !still_open {
            self.active = Some(Opening {
                mac,
                model,
                levels,
                received: at,
                started: Instant::now(),
            });
        } else if let Some(opening) = &mut self.active
            && opening.mac == mac
        {
            if state.lid_open == Some(false) {
                self.active = None;
            } else {
                opening.levels = levels;
            }
        }
        if let Some(open) = state.lid_open {
            pair.lid = Some((at, open));
        }
        self.active != old
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::podstate::DataSource;

    const ONE: Address = Address::new([1; 6]);
    const TWO: Address = Address::new([2; 6]);

    fn signal(ms: u64) -> Signal {
        Signal {
            received: SystemTime::UNIX_EPOCH + Duration::from_millis(ms),
            owner: ":1.42".into(),
        }
    }

    fn reading(lid: Option<bool>) -> PodState {
        let mut state = PodState::empty(DataSource::Ble);
        state.identity = Some(Identity {
            product_id: 0x2027,
            color: 0,
        });
        state.lid_open = lid;
        state
    }

    fn hear(lids: &mut Lids, mac: Address, ms: u64, lid: Option<bool>) -> bool {
        let event = signal(ms);
        lids.observe(mac, &event, &reading(lid), None, event.received)
    }

    #[test]
    fn closed_open_duplicate_and_rapid_reopen() {
        let mut lids = Lids::default();
        assert!(!hear(&mut lids, ONE, 0, Some(false)));
        assert!(hear(&mut lids, ONE, 1, Some(true)));
        assert_eq!(lids.active.unwrap().levels, [None; 3]);
        for ms in 2..60 {
            assert!(!hear(&mut lids, ONE, ms, Some(true)));
        }
        assert!(hear(&mut lids, ONE, 60, Some(false)));
        assert!(lids.active.is_none());
        assert!(hear(&mut lids, ONE, 61, Some(true)));
        assert_eq!(lids.active.unwrap().received, signal(61).received);
        assert!(!lids.observe(
            ONE,
            &signal(58),
            &reading(Some(false)),
            None,
            signal(62).received
        ));
        assert!(lids.active.is_some());
    }

    #[test]
    fn unknown_worn_pod_and_battery_changes_never_restart_the_card() {
        let mut lids = Lids::default();
        assert!(!hear(&mut lids, ONE, 1, None));
        assert!(hear(&mut lids, ONE, 2, Some(true)));
        let first = lids.active.unwrap();
        let mut worn = reading(None);
        worn.left_in_ear = Some(true);
        worn.left_battery = Some(0);
        worn.right_battery = Some(100);
        let event = signal(3);
        assert!(lids.observe(ONE, &event, &worn, None, event.received));
        let next = lids.active.unwrap();
        assert_eq!(next.levels, [Some(0), Some(100), None]);
        assert_eq!(first.started, next.started);
        worn.lid_open = Some(true);
        assert!(!lids.observe(ONE, &signal(4), &worn, None, signal(4).received));
    }

    #[test]
    fn restored_old_future_and_pre_sleep_reports_cannot_trigger() {
        let mut lids = Lids::default();
        let mut state = reading(Some(true));
        let event = signal(5000);
        state.restored = true;
        assert!(!lids.observe(ONE, &event, &state, None, event.received));
        state.restored = false;
        for ms in [4999, 8000] {
            assert!(!lids.observe(ONE, &event, &state, None, signal(ms).received));
        }
        assert!(!lids.observe(ONE, &event, &state, Some(event.received), event.received));
        assert!(lids.active.is_none());
    }

    #[test]
    fn resume_bluez_restart_and_silence_rearm_on_the_next_live_open_only() {
        let mut lids = Lids::default();
        assert!(hear(&mut lids, ONE, 1, Some(true)));
        assert!(!hear(&mut lids, ONE, 163001, Some(true)));
        assert!(hear(&mut lids, ONE, 344000, Some(true)));
        let event = signal(345000);
        let open = reading(Some(true));
        assert!(lids.observe(
            ONE,
            &event,
            &open,
            Some(signal(344500).received),
            event.received
        ));
        let mut restart = signal(345001);
        restart.owner = ":1.43".into();
        assert!(lids.observe(ONE, &restart, &open, None, restart.received));
        assert!(!lids.observe(ONE, &restart, &open, None, restart.received));
    }

    #[test]
    fn worn_pod_without_lid_does_not_prevent_rearm_after_missed_close() {
        let mut lids = Lids::default();
        assert!(hear(&mut lids, ONE, 1, Some(true)));
        for t in (5000..=185000).step_by(5000) {
            assert!(!hear(&mut lids, ONE, t, None));
        }
        assert!(hear(&mut lids, ONE, 185001, Some(true)));
        assert!(hear(&mut lids, ONE, 2, Some(true)), "clock set back");
    }

    #[test]
    fn later_packet_from_worn_earbud_keeps_the_only_lid_report_from_its_partner() {
        let mut lids = Lids::default();
        let mut worn = reading(None);
        worn.left_battery = Some(73);
        assert!(!lids.observe(ONE, &signal(3), &worn, None, signal(4).received));
        assert!(lids.observe(
            ONE,
            &signal(2),
            &reading(Some(true)),
            None,
            signal(5).received
        ));
        let opening = lids.active.unwrap();
        assert_eq!(opening.received, signal(2).received);
        assert_eq!(opening.levels, [Some(73), None, None]);
    }

    #[test]
    fn latest_opening_owns_the_corner_but_each_pair_rearms_separately() {
        let mut lids = Lids::default();
        assert!(hear(&mut lids, ONE, 1, Some(true)));
        assert!(hear(&mut lids, TWO, 2, Some(true)));
        assert!(!hear(&mut lids, ONE, 3, Some(true)));
        assert!(!hear(&mut lids, ONE, 4, Some(false)));
        assert_eq!(lids.active.unwrap().mac, TWO);
        assert!(hear(&mut lids, ONE, 5, Some(true)));
        assert_eq!(lids.active.unwrap().mac, ONE);
    }
}
