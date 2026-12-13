// SPDX-License-Identifier: GPL-3.0-or-later

#[derive(Default)]
pub(crate) struct ForegroundKey {
    previous: Option<bool>,
}

impl ForegroundKey {
    /// A reading starts only after the host owns the foreground. Prime the
    /// first reading so a key already held while switching apps won't toggle.
    pub(crate) fn pressed(&mut self, reading: Option<bool>) -> bool {
        let pressed = self.previous == Some(false) && reading == Some(true);
        self.previous = reading;
        pressed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_once_per_press_and_ignores_focus_changes() {
        let mut key = ForegroundKey::default();
        assert!(!key.pressed(Some(true)));
        assert!(!key.pressed(Some(false)));
        assert!(key.pressed(Some(true)));
        assert!(!key.pressed(Some(true)));
        assert!(!key.pressed(None));
        assert!(!key.pressed(Some(true)));
        assert!(!key.pressed(Some(false)));
        assert!(key.pressed(Some(true)));
    }
}
