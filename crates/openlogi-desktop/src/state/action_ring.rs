//! Actions Ring settings for the selected device.

use openlogi_core::binding::{
    ActionRingConfig, ActionRingEntry, ActionRingIcon, ActionRingSlot, RingAction,
};

use super::{AppState, DeviceRecord};

impl AppState {
    /// Actions Ring settings for the active device, including its implicit
    /// default layout when nothing has been persisted yet.
    #[must_use]
    pub fn current_action_ring(&self) -> ActionRingConfig {
        self.current_record()
            .and_then(DeviceRecord::persistent_config_key)
            .map(|key| self.config.action_ring(key))
            .unwrap_or_default()
    }

    /// Replace or clear one slot in the active device's default ring layout.
    pub fn commit_action_ring_slot(&mut self, slot: ActionRingSlot, action: Option<RingAction>) {
        let Some(key) = self
            .current_record()
            .and_then(DeviceRecord::persistent_config_key)
            .map(str::to_string)
        else {
            return;
        };
        self.config
            .edit(|config| config.set_action_ring_slot(&key, slot, action));
        self.persist_and_reload("Actions Ring slot");
    }

    /// Set or restore the action-derived icon for one active-device ring slot.
    pub fn commit_action_ring_icon(&mut self, slot: ActionRingSlot, icon: Option<ActionRingIcon>) {
        let Some(key) = self
            .current_record()
            .and_then(DeviceRecord::persistent_config_key)
            .map(str::to_string)
        else {
            return;
        };
        self.config
            .edit(|config| config.set_action_ring_icon(&key, slot, icon));
        self.persist_and_reload("Actions Ring icon");
    }

    /// Set or restore the action-derived label for one active-device ring slot.
    ///
    /// Returns whether the stored label actually changed.
    pub fn commit_action_ring_label(
        &mut self,
        slot: ActionRingSlot,
        label: Option<String>,
    ) -> bool {
        let Some(key) = self
            .current_record()
            .and_then(DeviceRecord::persistent_config_key)
            .map(str::to_string)
        else {
            return false;
        };
        let current = self
            .config
            .action_ring(&key)
            .default
            .slots
            .get(&slot)
            .and_then(ActionRingEntry::custom_label)
            .map(str::to_string);
        let next = label
            .map(|label| label.trim().to_string())
            .filter(|label| !label.is_empty());
        if current == next {
            return false;
        }
        self.config
            .edit(|config| config.set_action_ring_label(&key, slot, next));
        self.persist_and_reload("Actions Ring label");
        true
    }

    /// Enable or disable the active device's Actions Ring.
    pub fn commit_action_ring_enabled(&mut self, enabled: bool) {
        let Some(key) = self
            .current_record()
            .and_then(DeviceRecord::persistent_config_key)
            .map(str::to_string)
        else {
            return;
        };
        self.config
            .edit(|config| config.set_action_ring_enabled(&key, enabled));
        self.persist_and_reload("Actions Ring enabled state");
    }

    /// Enable or disable hover and activation haptics for the active ring.
    pub fn commit_action_ring_haptics(&mut self, enabled: bool) {
        let Some(key) = self
            .current_record()
            .and_then(DeviceRecord::persistent_config_key)
            .map(str::to_string)
        else {
            return;
        };
        self.config
            .edit(|config| config.set_action_ring_haptics(&key, enabled));
        self.persist_and_reload("Actions Ring haptics");
    }
}
