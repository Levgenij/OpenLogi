//! Eight-slot Actions Ring editor for the active device.

mod action_icons;
mod editor;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled,
    Subscription, Window, div, prelude::FluentBuilder as _, px, rgb, svg,
};
use gpui_base::Button as BaseButton;
use gpui_component::{
    Icon, IconName, Selectable as _, button::Button, h_flex, input::InputEvent, input::InputState,
    tooltip::Tooltip, v_flex,
};
use openlogi_core::binding::{
    Action, ActionRingEntry, ActionRingIcon, ActionRingLayout, ActionRingSlot,
};
use openlogi_ui::action_icons::RING_CANCEL_ICON;

use self::action_icons::action_icon_path;
use self::editor::action_library;
use crate::state::{AppState, DeviceRecord, StateEvent};
use crate::ui::action::localized_action_label;
use crate::ui::theme::{self, Palette, Typography as _};

/// Stateful Actions Ring editor. Ring configuration itself lives in
/// [`AppState`]; this entity owns selection and editor input state.
pub struct ActionRingPanel {
    focus_handle: FocusHandle,
    selected_slot: ActionRingSlot,
    application_input: Option<Entity<InputState>>,
    shortcut_input: Option<Entity<InputState>>,
    label_input: Option<Entity<InputState>>,
    label_slot: Option<ActionRingSlot>,
    library_scroll: ScrollHandle,
    #[expect(dead_code, reason = "held to keep the AppState subscription alive")]
    state_obs: Subscription,
    label_obs: Option<Subscription>,
}

impl ActionRingPanel {
    /// Create the editor and repaint it after any config/device change.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let state_obs = cx.subscribe(&AppState::global(cx), |this, _, event: &StateEvent, cx| {
            let relevant = match event {
                StateEvent::InventoryChanged | StateEvent::DeviceSelected(_) => {
                    this.label_slot = None;
                    true
                }
                StateEvent::BindingsChanged(key) => AppState::try_read(cx)
                    .and_then(AppState::current_record)
                    .is_some_and(|record| record.device_key() == *key),
                _ => false,
            };
            if relevant {
                cx.notify();
            }
        });
        Self {
            focus_handle: cx.focus_handle(),
            selected_slot: ActionRingSlot::Top,
            application_input: None,
            shortcut_input: None,
            label_input: None,
            label_slot: None,
            library_scroll: ScrollHandle::new(),
            state_obs,
            label_obs: None,
        }
    }

    fn select_slot(&mut self, slot: ActionRingSlot, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_slot == slot {
            return;
        }
        self.commit_pending_label(cx);
        self.selected_slot = slot;
        self.rebind_editors(window, cx);
        cx.notify();
    }

    fn rebind_editors(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let entry = AppState::try_read(cx)
            .map(AppState::current_action_ring)
            .unwrap_or_default()
            .default
            .slots
            .get(&self.selected_slot)
            .cloned();
        let stored = entry
            .as_ref()
            .and_then(ActionRingEntry::custom_label)
            .unwrap_or("")
            .to_string();
        let (shortcut, path) = match entry.as_ref().map(ActionRingEntry::action) {
            Some(Action::CustomShortcut(combo)) => (combo.rendered_label(), String::new()),
            Some(Action::OpenApplication(target)) => (String::new(), target.path().to_string()),
            _ => (String::new(), String::new()),
        };
        let input = self.replace_label_input(&stored, window, cx);
        self.label_slot = Some(self.selected_slot);
        self.library_scroll = ScrollHandle::new();
        set_draft_input(self.shortcut_input.as_ref(), &shortcut, window, cx);
        set_draft_input(self.application_input.as_ref(), &path, window, cx);
        input
    }

    fn label_field(
        &mut self,
        slot: ActionRingSlot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let input = match self.label_input.clone() {
            Some(input) if self.label_slot == Some(slot) => input,
            _ => self.rebind_editors(window, cx),
        };
        crate::ui::components::localize_placeholder(
            &input,
            tr!("Leave blank to use the action name."),
            window,
            cx,
        );
        input
    }

    fn replace_label_input(
        &mut self,
        stored: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        self.label_obs = None;
        self.label_input = None;
        let input = cx.new(|cx| {
            let mut state =
                InputState::new(window, cx).placeholder(tr!("Leave blank to use the action name."));
            if !stored.is_empty() {
                state.set_value(stored.to_string(), window, cx);
            }
            state
        });
        self.label_obs = Some(cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let Some(slot) = this.label_slot else {
                    return;
                };
                editor::commit_label(slot, input.read(cx).value().to_string(), cx);
            }
        }));
        self.label_input = Some(input.clone());
        input
    }

    fn commit_pending_label(&self, cx: &mut Context<Self>) {
        let Some(input) = &self.label_input else {
            return;
        };
        let Some(slot) = self.label_slot else {
            return;
        };
        editor::commit_label(slot, input.read(cx).value().to_string(), cx);
    }
}

impl Focusable for ActionRingPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ActionRingPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = theme::palette(cx);
        let ring = AppState::try_read(cx)
            .map(AppState::current_action_ring)
            .unwrap_or_default();
        let haptics_supported = current_device_supports_haptics(cx);
        let application_input = editor_input(
            &mut self.application_input,
            tr!("Application, folder path, or URL"),
            window,
            cx,
        );
        let shortcut_input = editor_input(
            &mut self.shortcut_input,
            tr!("Shortcut, e.g. Cmd+Shift+P"),
            window,
            cx,
        );
        let current_entry = ring.default.slots.get(&self.selected_slot);
        let label_input = self.label_field(self.selected_slot, window, cx);
        let view = cx.entity();

        v_flex()
            .w_full()
            .gap_4()
            .tab_group()
            .track_focus(&self.focus_handle)
            .child(
                v_flex()
                    .gap_1()
                    .child(div().text_subheading().child(tr!("Actions Ring")))
                    .child(
                        div()
                            .text_caption()
                            .text_color(pal.text_muted)
                            .child(tr!("Configure the eight actions shown around the cursor.")),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .justify_center()
                    .gap_4()
                    .child(ring_preview(&ring.default, self.selected_slot, &view, pal))
                    .child(action_library(
                        self.selected_slot,
                        current_entry,
                        &application_input,
                        &shortcut_input,
                        &label_input,
                        &self.library_scroll,
                        pal,
                    )),
            )
            .child(ring_settings(
                ring.enabled,
                ring.haptics,
                haptics_supported,
                pal,
            ))
    }
}

fn ring_settings(
    enabled: bool,
    haptics: bool,
    haptics_supported: bool,
    pal: Palette,
) -> impl IntoElement {
    v_flex()
        .gap_4()
        .child(settings_toggle(
            pal,
            tr!("Actions Ring"),
            tr!("Open at the current cursor position."),
            "ring-enabled",
            enabled,
            |state, enabled| {
                state.commit_action_ring_enabled(enabled);
            },
        ))
        .when(haptics_supported, |column| {
            column.child(settings_toggle(
                pal,
                tr!("Haptic feedback"),
                tr!("Play feedback when hovering and activating."),
                "ring-haptics",
                haptics,
                |state, enabled| {
                    state.commit_action_ring_haptics(enabled);
                },
            ))
        })
}

fn settings_toggle(
    pal: Palette,
    title: SharedString,
    caption: SharedString,
    id: &'static str,
    enabled: bool,
    commit: impl Fn(&mut AppState, bool) + 'static,
) -> impl IntoElement {
    h_flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            v_flex().child(div().text_body().child(title)).child(
                div()
                    .text_caption()
                    .text_color(pal.text_muted)
                    .child(caption),
            ),
        )
        .child(toggle_button(id, enabled, commit))
}

fn editor_input(
    state: &mut Option<Entity<InputState>>,
    placeholder: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut Context<ActionRingPanel>,
) -> Entity<InputState> {
    let placeholder = placeholder.into();
    let state = state
        .get_or_insert_with(|| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder.clone()))
        })
        .clone();
    // Callers pass a per-render `tr!` string, so a cached input follows a live
    // language switch instead of keeping the placeholder it was built with.
    crate::ui::components::localize_placeholder(&state, placeholder, window, cx);
    state
}

fn set_draft_input(
    input: Option<&Entity<InputState>>,
    value: &str,
    window: &mut Window,
    cx: &mut Context<ActionRingPanel>,
) {
    let Some(input) = input else {
        return;
    };
    if input.read(cx).value() == value {
        return;
    }
    input.update(cx, |state, cx| {
        state.set_value(value.to_string(), window, cx);
    });
}

fn slot_caption(entry: Option<&ActionRingEntry>) -> String {
    match entry {
        None => tr!("Empty slot").to_string(),
        Some(entry) => entry.custom_label().map_or_else(
            || localized_action_label(entry.action()).to_string(),
            str::to_string,
        ),
    }
}

fn current_device_supports_haptics(cx: &Context<ActionRingPanel>) -> bool {
    AppState::try_read(cx).is_some_and(|state| {
        state.current_record().is_some_and(|record| {
            record
                .capabilities
                .unwrap_or_else(|| {
                    openlogi_core::device::Capabilities::presumed_from_kind(record.kind)
                })
                .haptic_feedback
        })
    })
}

fn toggle_button(
    id: &'static str,
    enabled: bool,
    commit: impl Fn(&mut AppState, bool) + 'static,
) -> Button {
    Button::new(id)
        .compact()
        .label(if enabled { tr!("On") } else { tr!("Off") })
        .selected(enabled)
        .on_click(move |_, _, cx| {
            AppState::update(cx, |state, cx| {
                let key = state.current_record().map(DeviceRecord::device_key);
                commit(state, !enabled);
                if let Some(key) = key {
                    cx.emit(StateEvent::BindingsChanged(key));
                }
            });
        })
}

const PREVIEW_SIZE: f32 = 320.0;
const PREVIEW_RADIUS: f32 = 106.0;
const PREVIEW_SLOT_SIZE: f32 = 50.0;

fn ring_preview(
    layout: &ActionRingLayout,
    selected_slot: ActionRingSlot,
    view: &Entity<ActionRingPanel>,
    pal: Palette,
) -> impl IntoElement {
    div()
        .relative()
        .flex_none()
        .size(px(PREVIEW_SIZE))
        .child(
            div()
                .absolute()
                .left(px(24.0))
                .top(px(24.0))
                .size(px(PREVIEW_SIZE - 48.0))
                .rounded_full()
                .border_1()
                .border_color(pal.border)
                .bg(pal.panel),
        )
        .child(
            div()
                .absolute()
                .left(px(PREVIEW_SIZE / 2.0 - 24.0))
                .top(px(PREVIEW_SIZE / 2.0 - 24.0))
                .size(px(48.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(pal.muted)
                .text_color(pal.text_muted)
                .child(svg().path(RING_CANCEL_ICON).size(px(20.0)).flex_none()),
        )
        .children(ActionRingSlot::ALL.into_iter().map(|slot| {
            slot_button(
                slot,
                layout.slots.get(&slot),
                selected_slot == slot,
                view,
                pal,
            )
        }))
}

fn slot_button(
    slot: ActionRingSlot,
    entry: Option<&ActionRingEntry>,
    selected: bool,
    view: &Entity<ActionRingPanel>,
    pal: Palette,
) -> impl IntoElement {
    let index = slot.index();
    let (left, top) = slot.placement(PREVIEW_SIZE, PREVIEW_RADIUS, PREVIEW_SLOT_SIZE);
    let label = slot_caption(entry);
    let icon_path = entry.map(|entry| {
        entry.custom_icon().map_or_else(
            || action_icon_path(entry.action()),
            ActionRingIcon::asset_path,
        )
    });
    let accessible_label = label.clone();
    let selected_view = view.clone();

    BaseButton::new(("action-ring-slot", index))
        .selected(selected)
        .absolute()
        .left(px(left))
        .top(px(top))
        .size(px(PREVIEW_SLOT_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_2()
        .border_color(if selected {
            rgb(theme::ACCENT_BLUE).into()
        } else {
            pal.border
        })
        .bg(if selected {
            theme::accent_tint()
        } else {
            pal.control
        })
        .text_color(if selected {
            pal.text_primary
        } else {
            pal.text_muted
        })
        .cursor_pointer()
        .accessibility_label(accessible_label)
        .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
        .when_some(icon_path, |button, path| {
            button.child(svg().path(path).size(px(20.0)).text_color(if selected {
                pal.text_primary
            } else {
                pal.text_muted
            }))
        })
        .when(icon_path.is_none(), |button| {
            button.child(Icon::new(IconName::Plus).size_4())
        })
        .hover(move |button| {
            button.bg(if selected {
                theme::accent_tint_hover()
            } else {
                pal.control_hover
            })
        })
        .focus_visible(move |button| {
            button
                .border_color(rgb(theme::ACCENT_BLUE))
                .bg(if selected {
                    theme::accent_tint_hover()
                } else {
                    pal.control_hover
                })
        })
        .on_click(move |_, window, cx| {
            selected_view.update(cx, |panel, cx| {
                panel.select_slot(slot, window, cx);
            });
        })
}
