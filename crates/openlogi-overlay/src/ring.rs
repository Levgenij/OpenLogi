//! The ring itself: the GPUI view, and the window it is drawn in.
//!
//! Placement is the interesting part — the panel is centred on the cursor and
//! clamped to the display it came up on, so a ring raised near a screen edge
//! stays whole instead of being cut off.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, Bounds, Context, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, Point, Render, SharedString, Size, StatefulInteractiveElement as _,
    Styled, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div,
    ease_out_quint, point, prelude::FluentBuilder as _, px, svg, transparent_black,
};
use openlogi_core::binding::ActionRingSlot;
use openlogi_ipc::ActionRingInvocation;
use openlogi_ui::action_icons::RING_CANCEL_ICON;
use openlogi_ui::color;
use tokio::sync::mpsc;

use crate::agent::OverlayCommand;
use crate::platform;

pub(crate) const WINDOW_SIZE: f32 = 360.0;
pub(crate) const SLOT_SIZE: f32 = 54.0;
const SLOT_HOVER_GROW: f32 = 12.0;
pub(crate) const RADIUS: f32 = 122.0;
const PANEL_DIAMETER: f32 = WINDOW_SIZE - 36.0;

/// The ring's own neutral scale. It floats over whatever is on the desktop, so
/// unlike the settings app it cannot take its surfaces from the OS appearance —
/// it commits to a dark panel and rides its own contrast. Only the accent is
/// shared (`openlogi_ui::color`); these greys are local by nature.
const PANEL: Hsla = neutral(0.06, 0.82);
const SLOT_RESTING: Hsla = neutral(0.16, 0.98);
const CANCEL_RESTING: Hsla = neutral(0.20, 0.98);
const GLYPH: Hsla = neutral(0.98, 1.0);
const LABEL: Hsla = neutral(0.94, 1.0);
const CANCEL_GLYPH: Hsla = neutral(0.82, 1.0);

const fn neutral(lightness: f32, alpha: f32) -> Hsla {
    Hsla {
        h: 0.0,
        s: 0.0,
        l: lightness,
        a: alpha,
    }
}

/// The accent deepened for the dark panel: the brand lightness sits too close to
/// the white glyph a selected slot carries, so the fill drops to `0.48` and the
/// ring around it rises to `0.78`. Both keep the brand hue and saturation.
const SELECTED_FILL_L: f32 = 0.48;
const SELECTED_BORDER_L: f32 = 0.78;

pub(crate) struct RingView {
    invocation: ActionRingInvocation,
    commands: mpsc::UnboundedSender<OverlayCommand>,
    hovered: Option<ActionRingSlot>,
}

impl RingView {
    /// Open a view on `invocation`, reporting interactions through `commands`.
    pub(crate) const fn new(
        invocation: ActionRingInvocation,
        commands: mpsc::UnboundedSender<OverlayCommand>,
    ) -> Self {
        Self {
            invocation,
            commands,
            hovered: None,
        }
    }

    /// The ring session this view is showing.
    pub(crate) const fn session_id(&self) -> u64 {
        self.invocation.session_id
    }

    /// Report this ring cancelled. The window is closed by the caller, which
    /// is the only one holding the handle.
    pub(crate) fn cancel(&self) {
        let _ = self.commands.send(OverlayCommand::Cancel {
            session_id: self.invocation.session_id,
        });
    }

    fn slot_element(
        &self,
        slot: ActionRingSlot,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let presentation = self.invocation.slots.get(&slot)?;
        let icon_path = presentation.icon.asset_path();
        let selected = self.hovered == Some(slot);
        let (left, top) = slot.placement(WINDOW_SIZE, RADIUS, SLOT_SIZE);
        let session_id = self.invocation.session_id;
        let activate = self.commands.clone();
        let hover = Animation::new(Duration::from_millis(180)).with_easing(ease_out_back);
        let element = div()
            .id(("ring-slot", slot.index()))
            .absolute()
            .left(px(left))
            .top(px(top))
            .size(px(SLOT_SIZE))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(if selected {
                color::accent_at_lightness(SELECTED_FILL_L)
            } else {
                SLOT_RESTING
            })
            .when(selected, |slot| {
                slot.border_2()
                    .border_color(color::accent_at_lightness(SELECTED_BORDER_L))
            })
            .text_color(GLYPH)
            .cursor_pointer()
            .active(|slot| slot.opacity(0.82))
            .child(svg().path(icon_path).size(px(22.0)).text_color(GLYPH))
            .on_hover(cx.listener(move |this, hovered, _, cx| {
                if *hovered && this.hovered != Some(slot) {
                    this.hovered = Some(slot);
                    let _ = this
                        .commands
                        .send(OverlayCommand::Hover { session_id, slot });
                    cx.notify();
                } else if !*hovered && this.hovered == Some(slot) {
                    this.hovered = None;
                    cx.notify();
                }
            }))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                let _ = activate.send(OverlayCommand::Activate { session_id, slot });
                window.remove_window();
            });
        Some(if selected {
            element
                .with_animation(
                    ("ring-slot-hover", slot.index()),
                    hover,
                    move |el, delta| {
                        let size = SLOT_SIZE + SLOT_HOVER_GROW * delta;
                        let adjust = (size - SLOT_SIZE) / 2.0;
                        el.left(px(left - adjust))
                            .top(px(top - adjust))
                            .size(px(size))
                    },
                )
                .into_any_element()
        } else {
            element.into_any_element()
        })
    }
}

impl Render for RingView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session_id = self.invocation.session_id;
        let root_commands = self.commands.clone();
        let center_commands = self.commands.clone();
        let hovered_label = self.hovered.and_then(|slot| {
            let presentation = self.invocation.slots.get(&slot)?;
            // User-authored labels render verbatim: passing them through the
            // localization table would translate any label that happens to
            // collide with a known key ("Copy" → "Copier" under fr).
            let label = if presentation.literal {
                presentation.label.clone()
            } else {
                rust_i18n::t!(presentation.label.as_str()).into_owned()
            };
            Some(SharedString::from(label))
        });
        let slots = ActionRingSlot::ALL
            .into_iter()
            .filter_map(|slot| self.slot_element(slot, cx))
            .collect::<Vec<_>>();

        let ring = div()
            .relative()
            .size_full()
            .bg(transparent_black())
            .child(enter_halo())
            .child(panel_disc())
            .children(slots)
            .child(cancel_control(session_id, center_commands))
            .when_some(hovered_label, |ring, label| ring.child(slot_label(label)))
            .with_animation(
                "ring-enter",
                Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                Styled::opacity,
            );

        div()
            .id("ring-root")
            .size_full()
            .bg(transparent_black())
            .on_click(move |_, window, _| {
                let _ = root_commands.send(OverlayCommand::Cancel { session_id });
                window.remove_window();
            })
            .child(ring)
    }
}

fn enter_halo() -> impl IntoElement {
    let mut fill = color::accent();
    fill.a = 0.32;
    div().absolute().rounded_full().bg(fill).with_animation(
        "ring-halo",
        Animation::new(Duration::from_millis(320)).with_easing(ease_out_quint()),
        |el, delta| {
            let size = (WINDOW_SIZE - 8.0) * (0.52 + 0.58 * delta);
            let inset = (WINDOW_SIZE - size) / 2.0;
            el.left(px(inset))
                .top(px(inset))
                .size(px(size))
                .opacity(((1.0 - delta) * 0.85).clamp(0.0, 1.0))
        },
    )
}

fn panel_disc() -> impl IntoElement {
    let mut ring = color::accent_at_lightness(0.58);
    ring.a = 0.55;
    div()
        .absolute()
        .rounded_full()
        .bg(PANEL)
        .border_2()
        .border_color(ring)
        .with_animation(
            "ring-panel",
            Animation::new(Duration::from_millis(320)).with_easing(ease_out_back),
            |el, delta| {
                let size = PANEL_DIAMETER * (0.58 + 0.42 * delta);
                let inset = (WINDOW_SIZE - size) / 2.0;
                el.left(px(inset)).top(px(inset)).size(px(size))
            },
        )
}

fn cancel_control(
    session_id: u64,
    commands: mpsc::UnboundedSender<OverlayCommand>,
) -> impl IntoElement {
    div()
        .id("ring-cancel")
        .absolute()
        .left(px(WINDOW_SIZE / 2.0 - 24.0))
        .top(px(WINDOW_SIZE / 2.0 - 24.0))
        .size(px(48.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(CANCEL_RESTING)
        .text_color(CANCEL_GLYPH)
        .cursor_pointer()
        .hover(|cancel| cancel.bg(neutral(0.30, 0.98)).text_color(GLYPH))
        .active(|cancel| cancel.opacity(0.78))
        .child(svg().path(RING_CANCEL_ICON).size(px(20.0)).flex_none())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            let _ = commands.send(OverlayCommand::Cancel { session_id });
            window.remove_window();
        })
}

fn slot_label(label: SharedString) -> impl IntoElement {
    div()
        .absolute()
        .left(px(WINDOW_SIZE / 2.0 - 80.0))
        .top(px(WINDOW_SIZE / 2.0 + 34.0))
        .w(px(160.0))
        .text_center()
        .text_sm()
        .text_color(LABEL)
        .child(label)
        .with_animation(
            "ring-label",
            Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
            Styled::opacity,
        )
}

/// Overshoots slightly past 1 then settles - the branded ring pop.
fn ease_out_back(t: f32) -> f32 {
    const C1: f32 = 1.70158;
    const C3: f32 = C1 + 1.0;
    1.0 + C3 * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2)
}

/// Convert a physical screen point into GPUI logical pixels at `scale`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "screen coordinates fit in f32; GPUI window bounds are f32 pixels"
)]
fn physical_cursor_to_logical(x: f64, y: f64, scale: f64) -> Point<Pixels> {
    let scale = scale.max(f64::EPSILON);
    point(px((x / scale) as f32), px((y / scale) as f32))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "native cursor coordinates are screen-sized and exactly usable as GPUI f32 pixels"
)]
fn cursor_in_gpui_space(cursor: &openlogi_hook::CursorPosition) -> Point<Pixels> {
    point(px(cursor.x as f32), px(cursor.y as f32))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "native cursor coordinates are screen-sized and exactly usable as GPUI f32 pixels"
)]
pub(crate) fn ring_window_options(cx: &mut gpui::App) -> WindowOptions {
    let cursor = openlogi_hook::cursor_position();
    let size = Size::new(px(WINDOW_SIZE), px(WINDOW_SIZE));
    // macOS: GPUI zeroes every display origin, so the hook's global point has
    // to be translated into that display's space via CoreGraphics.
    // Windows: GPUI bounds are already global logical pixels, while
    // GetCursorPos is physical - divide by the monitor DPI or the ring
    // appears down and to the right of the cursor.
    let native_display = cursor
        .as_ref()
        .and_then(|cursor| platform::display_containing(cursor.x, cursor.y));
    let (display_id, center, display_bounds) = match (cursor.as_ref(), native_display) {
        (Some(cursor), Some(display)) if cfg!(target_os = "macos") => (
            Some(gpui::DisplayId::from(display.id)),
            point(
                px((cursor.x - display.origin.0) as f32),
                px((cursor.y - display.origin.1) as f32),
            ),
            Some(Bounds::new(
                Point::default(),
                Size::new(px(display.size.0 as f32), px(display.size.1 as f32)),
            )),
        ),
        (Some(cursor), Some(display)) => (
            Some(gpui::DisplayId::from(display.id)),
            physical_cursor_to_logical(cursor.x, cursor.y, display.scale),
            Some(Bounds::new(
                point(px(display.origin.0 as f32), px(display.origin.1 as f32)),
                Size::new(px(display.size.0 as f32), px(display.size.1 as f32)),
            )),
        ),
        _ => {
            let cursor_point = cursor.as_ref().map(cursor_in_gpui_space);
            let display = cursor_point
                .and_then(|cursor| {
                    cx.displays()
                        .into_iter()
                        .find(|display| display.bounds().contains(&cursor))
                })
                .or_else(|| cx.primary_display());
            let center = cursor_point
                .or_else(|| display.as_ref().map(|display| display.bounds().center()))
                .unwrap_or_default();
            let bounds = display.as_ref().map(|display| display.bounds());
            (display.map(|display| display.id()), center, bounds)
        }
    };
    let desired_origin = point(center.x - size.width / 2.0, center.y - size.height / 2.0);
    let origin = display_bounds.map_or(desired_origin, |display_bounds| {
        clamp_window_origin(desired_origin, size, display_bounds)
    });
    let bounds = Bounds::new(origin, size);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id,
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some("openlogi-action-ring".to_string()),
        ..WindowOptions::default()
    }
}

pub(crate) fn clamp_window_origin(
    desired: Point<Pixels>,
    window_size: Size<Pixels>,
    display: Bounds<Pixels>,
) -> Point<Pixels> {
    let max = point(
        display.right() - window_size.width,
        display.bottom() - window_size.height,
    );
    desired.clamp(&display.origin, &max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_origin_is_clamped_to_the_display() {
        let display = Bounds::new(point(px(100.0), px(50.0)), Size::new(px(800.0), px(600.0)));
        let size = Size::new(px(400.0), px(400.0));
        assert_eq!(
            clamp_window_origin(point(px(-50.0), px(-50.0)), size, display),
            point(px(100.0), px(50.0))
        );
        assert_eq!(
            clamp_window_origin(point(px(700.0), px(500.0)), size, display),
            point(px(500.0), px(250.0))
        );
    }

    #[test]
    fn overlay_origin_stays_cursor_centered_away_from_edges() {
        let display = Bounds::new(Point::default(), Size::new(px(1600.0), px(1000.0)));
        let desired = point(px(600.0), px(300.0));
        assert_eq!(
            clamp_window_origin(desired, Size::new(px(400.0), px(400.0)), display),
            desired
        );
    }

    #[test]
    fn physical_cursor_converts_through_display_scale() {
        assert_eq!(
            physical_cursor_to_logical(1500.0, 900.0, 1.5),
            point(px(1000.0), px(600.0))
        );
        assert_eq!(
            physical_cursor_to_logical(960.0, 540.0, 1.0),
            point(px(960.0), px(540.0))
        );
    }

    #[test]
    fn ease_out_back_starts_at_zero_and_settles_at_one() {
        assert!((ease_out_back(0.0)).abs() < 0.001);
        assert!((ease_out_back(1.0) - 1.0).abs() < f32::EPSILON);
        assert!(ease_out_back(0.7) > 1.0);
    }
}
