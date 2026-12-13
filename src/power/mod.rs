pub mod monitor;

use crate::config::PausePolicy;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PauseReasons(u32);

impl PauseReasons {
    pub const NONE: Self = Self(0);
    pub const MANUAL: Self = Self(1 << 0);
    pub const OCCLUDED: Self = Self(1 << 1);
    pub const BATTERY: Self = Self(1 << 2);
    pub const SESSION_LOCKED: Self = Self(1 << 3);
    pub const DISPLAY_OFF: Self = Self(1 << 4);

    pub fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub fn remove(&mut self, other: Self) {
        self.0 &= !other.0;
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

pub struct PauseCoordinator {
    raw_reasons: PauseReasons,
    policy: PausePolicy,
    pause_on_battery: bool,
}

impl PauseCoordinator {
    pub fn new(policy: PausePolicy, pause_on_battery: bool) -> Self {
        Self {
            raw_reasons: PauseReasons::NONE,
            policy,
            pause_on_battery,
        }
    }

    pub fn effective_reasons(&self) -> PauseReasons {
        let mut r = self.raw_reasons;
        if self.policy == PausePolicy::Never {
            r.remove(PauseReasons::OCCLUDED);
        }
        if !self.pause_on_battery {
            r.remove(PauseReasons::BATTERY);
        }
        r
    }

    pub fn is_paused(&self) -> bool {
        !self.effective_reasons().is_empty()
    }

    pub fn is_manual_paused(&self) -> bool {
        self.raw_reasons.contains(PauseReasons::MANUAL)
    }

    pub fn set_reason(&mut self, flag: PauseReasons, active: bool) -> Option<bool> {
        let before = self.is_paused();
        if active {
            self.raw_reasons.insert(flag);
        } else {
            self.raw_reasons.remove(flag);
        }
        let after = self.is_paused();
        if before != after {
            Some(after)
        } else {
            None
        }
    }

    pub fn toggle_manual(&mut self) -> (bool, Option<bool>) {
        let next_manual = !self.is_manual_paused();
        let transition = self.set_reason(PauseReasons::MANUAL, next_manual);
        (next_manual, transition)
    }

    pub fn set_policy(&mut self, policy: PausePolicy) -> Option<bool> {
        let before = self.is_paused();
        self.policy = policy;
        let after = self.is_paused();
        if before != after {
            Some(after)
        } else {
            None
        }
    }

    pub fn set_pause_on_battery(&mut self, enabled: bool) -> Option<bool> {
        let before = self.is_paused();
        self.pause_on_battery = enabled;
        let after = self.is_paused();
        if before != after {
            Some(after)
        } else {
            None
        }
    }

    pub fn summary_label(&self) -> &'static str {
        let eff = self.effective_reasons();
        if eff.is_empty() {
            "Playing"
        } else if eff.contains(PauseReasons::MANUAL) {
            "Paused (Manual)"
        } else if eff.contains(PauseReasons::SESSION_LOCKED) {
            "Paused (Locked)"
        } else if eff.contains(PauseReasons::DISPLAY_OFF) {
            "Paused (Display Off)"
        } else if eff.contains(PauseReasons::BATTERY) {
            "Paused (Battery)"
        } else if eff.contains(PauseReasons::OCCLUDED) {
            "Paused (App Maximized)"
        } else {
            "Paused"
        }
    }

    pub fn localized_label(&self, s: &'static crate::i18n::Strings) -> &'static str {
        let eff = self.effective_reasons();
        if eff.is_empty() {
            s.playing
        } else if eff.contains(PauseReasons::MANUAL) {
            s.paused_manual
        } else if eff.contains(PauseReasons::SESSION_LOCKED) {
            s.paused_locked
        } else if eff.contains(PauseReasons::DISPLAY_OFF) {
            s.paused_display_off
        } else if eff.contains(PauseReasons::BATTERY) {
            s.paused_battery
        } else if eff.contains(PauseReasons::OCCLUDED) {
            s.paused_occluded
        } else {
            s.paused_generic
        }
    }

    pub fn reason_names(&self) -> Vec<&'static str> {
        let eff = self.effective_reasons();
        let mut names = Vec::new();
        if eff.contains(PauseReasons::MANUAL) {
            names.push("MANUAL");
        }
        if eff.contains(PauseReasons::OCCLUDED) {
            names.push("OCCLUDED");
        }
        if eff.contains(PauseReasons::BATTERY) {
            names.push("BATTERY");
        }
        if eff.contains(PauseReasons::SESSION_LOCKED) {
            names.push("SESSION_LOCKED");
        }
        if eff.contains(PauseReasons::DISPLAY_OFF) {
            names.push("DISPLAY_OFF");
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_reasons_require_all_cleared() {
        let mut pc = PauseCoordinator::new(PausePolicy::Maximized, true);
        assert!(!pc.is_paused());

        // Manual pause flips to paused
        assert_eq!(pc.set_reason(PauseReasons::MANUAL, true), Some(true));
        // Occluded while already manual paused -> no flip
        assert_eq!(pc.set_reason(PauseReasons::OCCLUDED, true), None);
        assert!(pc.is_paused());

        // Un-occluding does NOT resume because manual is still set
        assert_eq!(pc.set_reason(PauseReasons::OCCLUDED, false), None);
        assert!(pc.is_paused());

        // Clearing manual flips back to playing
        assert_eq!(pc.set_reason(PauseReasons::MANUAL, false), Some(false));
        assert!(!pc.is_paused());
    }

    #[test]
    fn policy_never_ignores_occlusion() {
        let mut pc = PauseCoordinator::new(PausePolicy::Maximized, true);
        assert_eq!(pc.set_reason(PauseReasons::OCCLUDED, true), Some(true));
        assert!(pc.is_paused());

        assert_eq!(pc.set_policy(PausePolicy::Never), Some(false));
        assert!(!pc.is_paused());

        assert_eq!(pc.set_policy(PausePolicy::Fullscreen), Some(true));
        assert!(pc.is_paused());
    }

    #[test]
    fn battery_toggle_updates_effective_state() {
        let mut pc = PauseCoordinator::new(PausePolicy::Never, true);
        assert_eq!(pc.set_reason(PauseReasons::BATTERY, true), Some(true));
        assert_eq!(pc.summary_label(), "Paused (Battery)");

        assert_eq!(pc.set_pause_on_battery(false), Some(false));
        assert_eq!(pc.summary_label(), "Playing");
    }
}
