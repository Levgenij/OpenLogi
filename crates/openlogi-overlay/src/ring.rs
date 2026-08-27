//! The ring itself: the GPUI view, and the window it is drawn in.
//!
//! Placement is the interesting part - the panel is centred on the cursor and
//! clamped to the display it came up on, so a ring raised near a screen edge
//! stays whole instead of being cut off. Motion is driven from a 16 ms ticker
//! rather than GPUI oneshot animations, so hover cannot snap and the ambient
//! field keeps moving while the ring is showing.

use std::f32::consts::PI;
use std::time::{Duration, Instant};

use gpui::{
    Background, Bounds, Context, Hsla, InteractiveElement, IntoElement, ParentElement, PathBuilder,
    Pixels, Point, Render, SharedString, Size, StatefulInteractiveElement as _, Styled, Task,
    Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, canvas, div,
    linear_color_stop, linear_gradient, point, px, svg, transparent_black,
};
use openlogi_core::binding::ActionRingSlot;
use openlogi_ipc::ActionRingInvocation;
use openlogi_ui::action_icons::RING_CANCEL_ICON;
use openlogi_ui::color;
use tokio::sync::mpsc;

use crate::agent::OverlayCommand;
use crate::platform;

pub(crate) const WINDOW_SIZE: f32 = 560.0;
pub(crate) const SLOT_SIZE: f32 = 34.0;
pub(crate) const RADIUS: f32 = 190.0;
const PILL_W: f32 = 132.0;
const PILL_H: f32 = SLOT_SIZE;
const HOVER_RING: f32 = 64.0;
const ENTER_SECS: f32 = 0.294;
const EXIT_SECS: f32 = 0.196;
const HOVER_TAU: f32 = 0.09;
const ARC_SPAN: f32 = 0.70;
const ARC_SPIN: f32 = 0.55;
const ARC_TAU: f32 = 0.13;
const ARC_PIECES: u8 = 8;
const FRAME: Duration = Duration::from_millis(16);
const EXIT: Duration = Duration::from_millis(196);

const GLYPH: Hsla = neutral(0.98, 1.0);
const INK: Hsla = neutral(0.08, 1.0);
const CANCEL_GLYPH: Hsla = neutral(0.84, 1.0);

const fn neutral(lightness: f32, alpha: f32) -> Hsla {
    Hsla {
        h: 0.0,
        s: 0.0,
        l: lightness,
        a: alpha,
    }
}

pub(crate) struct RingView {
    invocation: ActionRingInvocation,
    commands: mpsc::UnboundedSender<OverlayCommand>,
    hovered: Option<ActionRingSlot>,
    hover_t: [f32; 8],
    arc_angle: f32,
    born: Instant,
    last_tick: Instant,
    closing: bool,
    close_started: Option<Instant>,
    motion: Option<Task<()>>,
}

impl RingView {
    /// Open a view on `invocation`, reporting interactions through `commands`.
    pub(crate) fn mount(
        invocation: ActionRingInvocation,
        commands: mpsc::UnboundedSender<OverlayCommand>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            invocation,
            commands,
            hovered: None,
            hover_t: [0.0; 8],
            arc_angle: 0.0,
            born: Instant::now(),
            last_tick: Instant::now(),
            closing: false,
            close_started: None,
            motion: None,
        };
        view.motion = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                if this.update(cx, RingView::tick).is_err() {
                    break;
                }
            }
        }));
        view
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

    /// Play the bubble-out, then drop the window. Safe to call twice.
    pub(crate) fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.close_started = Some(Instant::now());
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(EXIT).await;
            let _ = this.update(cx, |_, cx| {
                let id = cx.entity_id();
                cx.with_window(id, |window, _| window.remove_window());
            });
        })
        .detach();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.last_tick).as_secs_f32();
        self.last_tick = now;
        let reduce = cx.reduce_motion();
        for (index, slot) in ActionRingSlot::ALL.iter().enumerate() {
            let target = if self.hovered == Some(*slot) {
                1.0
            } else {
                0.0
            };
            self.hover_t[index] = if reduce {
                target
            } else {
                smooth_towards(self.hover_t[index], target, dt, HOVER_TAU)
            };
        }
        let heading = self.hovered.map(slot_heading);
        self.arc_angle = if reduce {
            heading.unwrap_or(self.arc_angle)
        } else if let Some(heading) = heading {
            lerp_angle(self.arc_angle, heading, dt, ARC_TAU)
        } else {
            self.arc_angle + ARC_SPIN * dt
        };
        cx.notify();
    }

    fn presence(&self, cx: &Context<Self>) -> Presence {
        presence_at(
            self.born,
            self.close_started,
            Instant::now(),
            cx.reduce_motion(),
        )
    }

    fn slot_element(
        &self,
        slot: ActionRingSlot,
        scale: f32,
        hover_t: f32,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let presentation = self.invocation.slots.get(&slot)?;
        let icon_path = presentation.icon.asset_path();
        let caption = slot_caption(presentation);
        let (left, top) = slot_origin(slot, WINDOW_SIZE, RADIUS * scale);
        let session_id = self.invocation.session_id;
        let activate = self.commands.clone();
        let ink = lerp_hsla(GLYPH, INK, hover_t);
        Some(
            div()
                .id(("ring-slot", slot.index()))
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(PILL_W))
                .h(px(PILL_H))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(px(12.0))
                .rounded_full()
                .bg(slot_fill(hover_t))
                .text_color(ink)
                .cursor_pointer()
                .child(
                    svg()
                        .path(icon_path)
                        .size(px(16.0))
                        .flex_none()
                        .text_color(ink),
                )
                .child(div().w(px(92.0)).text_xs().truncate().child(caption))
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
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let _ = activate.send(OverlayCommand::Activate { session_id, slot });
                    this.dismiss(cx);
                }))
                .into_any_element(),
        )
    }
}

impl Render for RingView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session_id = self.invocation.session_id;
        let root_commands = self.commands.clone();
        let center_commands = self.commands.clone();
        let presence = self.presence(cx);
        let elapsed = Instant::now()
            .saturating_duration_since(self.born)
            .as_secs_f32();
        let slots = ActionRingSlot::ALL
            .into_iter()
            .zip(self.hover_t)
            .filter_map(|(slot, hover_t)| self.slot_element(slot, presence.scale, hover_t, cx))
            .collect::<Vec<_>>();
        let reduce = cx.reduce_motion();

        let ring = div()
            .relative()
            .size_full()
            .bg(transparent_black())
            .opacity(presence.opacity)
            .child(ambient_field(
                elapsed,
                presence.scale,
                self.hover_t,
                self.arc_angle,
                reduce,
            ))
            .children(slots)
            .child(cancel_control(session_id, center_commands, cx));

        div()
            .id("ring-root")
            .size_full()
            .bg(transparent_black())
            .on_click(cx.listener(move |this, _, _, cx| {
                let _ = root_commands.send(OverlayCommand::Cancel { session_id });
                this.dismiss(cx);
            }))
            .child(ring)
    }
}

#[derive(Clone, Copy)]
struct Presence {
    scale: f32,
    opacity: f32,
}

fn presence_at(
    born: Instant,
    close_started: Option<Instant>,
    now: Instant,
    reduce: bool,
) -> Presence {
    if reduce {
        let closing = close_started.is_some();
        return Presence {
            scale: if closing { 0.86 } else { 1.0 },
            opacity: if closing { 0.0 } else { 1.0 },
        };
    }
    let enter = ease_out_cubic(now.saturating_duration_since(born).as_secs_f32() / ENTER_SECS);
    let (exit_scale, exit_opacity) = close_started.map_or((1.0, 1.0), |started| {
        let t = ease_in_cubic(now.saturating_duration_since(started).as_secs_f32() / EXIT_SECS);
        (1.0 - 0.22 * t, 1.0 - t)
    });
    Presence {
        scale: (0.62 + 0.38 * enter) * exit_scale,
        opacity: ease_out_cubic((enter * 1.6).min(1.0)) * exit_opacity,
    }
}

fn slot_fill(hover_t: f32) -> Background {
    let rest_top = Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.18,
        a: 0.92,
    };
    let rest_bot = Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.10,
        a: 0.92,
    };
    let hot_top = Hsla {
        h: 0.0,
        s: 0.0,
        l: 1.0,
        a: 1.0,
    };
    let hot_bot = Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.86,
        a: 1.0,
    };
    linear_gradient(
        160.0,
        linear_color_stop(lerp_hsla(rest_top, hot_top, hover_t), 0.0),
        linear_color_stop(lerp_hsla(rest_bot, hot_bot, hover_t), 1.0),
    )
}

fn lerp_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    Hsla {
        h: a.h + (b.h - a.h) * t,
        s: a.s + (b.s - a.s) * t,
        l: a.l + (b.l - a.l) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn slot_caption(presentation: &openlogi_ipc::ActionRingPresentation) -> SharedString {
    let label = if presentation.literal {
        presentation.label.clone()
    } else {
        rust_i18n::t!(presentation.label.as_str()).into_owned()
    };
    SharedString::from(label)
}

fn slot_origin(slot: ActionRingSlot, canvas: f32, radius: f32) -> (f32, f32) {
    let (x, y) = slot.unit_offset();
    (
        canvas / 2.0 + x * radius - PILL_W / 2.0,
        canvas / 2.0 + y * radius - PILL_H / 2.0,
    )
}

fn cancel_control(
    session_id: u64,
    commands: mpsc::UnboundedSender<OverlayCommand>,
    cx: &mut Context<RingView>,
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
        .bg(linear_gradient(
            145.0,
            linear_color_stop(color::accent().alpha(0.28), 0.0),
            linear_color_stop(color::accent().alpha(0.06), 1.0),
        ))
        .text_color(CANCEL_GLYPH)
        .cursor_pointer()
        .hover(|cancel| {
            cancel
                .bg(linear_gradient(
                    145.0,
                    linear_color_stop(color::accent_at_lightness(0.52), 0.0),
                    linear_color_stop(color::accent_at_lightness(0.28), 1.0),
                ))
                .text_color(GLYPH)
        })
        .child(svg().path(RING_CANCEL_ICON).size(px(20.0)).flex_none())
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            let _ = commands.send(OverlayCommand::Cancel { session_id });
            this.dismiss(cx);
        }))
}

fn ambient_field(
    elapsed: f32,
    scale: f32,
    hover_t: [f32; 8],
    arc_angle: f32,
    reduce: bool,
) -> impl IntoElement {
    canvas(
        |bounds, _, _| bounds,
        move |bounds, _, window, _| {
            paint_ambient(window, bounds, elapsed, scale, hover_t, arc_angle, reduce);
        },
    )
    .absolute()
    .size_full()
}

fn paint_ambient(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    elapsed: f32,
    scale: f32,
    hover_t: [f32; 8],
    arc_angle: f32,
    reduce: bool,
) {
    let center = bounds.center();
    let breath = if reduce {
        1.0
    } else {
        0.5 + 0.5 * (elapsed * 1.15).sin()
    };
    let parked = hover_t.iter().copied().fold(0.0_f32, f32::max);
    paint_hub_glow(window, center, scale, breath);
    paint_hud_tracks(
        window,
        center,
        scale,
        breath,
        HudMotion {
            elapsed,
            arc_angle,
            parked,
            reduce,
        },
    );
    for (slot, amount) in ActionRingSlot::ALL.into_iter().zip(hover_t) {
        if amount >= 0.02 {
            let (ux, uy) = slot.unit_offset();
            paint_hover_bubble(window, center, scale, elapsed, (ux, uy, amount), reduce);
        }
    }
}

fn paint_hub_glow(window: &mut Window, center: Point<Pixels>, scale: f32, breath: f32) {
    for (radius, alpha) in [
        (72.0 * scale, 0.12 + 0.05 * breath),
        (48.0 * scale, 0.16 + 0.06 * breath),
        (28.0 * scale, 0.22),
    ] {
        if let Some(path) = ellipse_path(center, radius, None) {
            window.paint_path(path, accent_wash(145.0, alpha));
        }
    }
}

fn paint_hud_tracks(
    window: &mut Window,
    center: Point<Pixels>,
    scale: f32,
    breath: f32,
    motion: HudMotion,
) {
    let track = RADIUS * scale;
    let inner = track * 0.62;
    let outer = track * 1.16;
    let grid = Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.58,
        a: 0.10 + 0.04 * breath,
    };
    for radius in [inner, track, outer] {
        if let Some(path) = ellipse_path(center, radius, Some(1.0)) {
            window.paint_path(path, grid);
        }
    }
    for slot in ActionRingSlot::ALL {
        let (x, y) = slot.unit_offset();
        if let Some(path) = radial_spoke(center, inner, outer, y.atan2(x)) {
            window.paint_path(path, grid.alpha(grid.a * 0.7));
        }
    }
    paint_gradient_arc(
        window,
        center,
        track,
        motion.arc_angle - ARC_SPAN / 2.0,
        ARC_SPAN,
        0.34 + 0.50 * motion.parked,
        2.8,
    );
    if !motion.reduce {
        let drift = motion.elapsed * ARC_SPIN;
        let ambient = (1.0 - 0.78 * motion.parked).max(0.08);
        paint_gradient_arc(
            window,
            center,
            inner,
            drift + 1.15,
            0.55,
            0.22 * ambient,
            2.0,
        );
        paint_gradient_arc(
            window,
            center,
            outer,
            drift + 2.30,
            0.48,
            0.16 * ambient,
            1.8,
        );
    }
}

#[derive(Clone, Copy)]
struct HudMotion {
    elapsed: f32,
    arc_angle: f32,
    parked: f32,
    reduce: bool,
}

fn paint_hover_bubble(
    window: &mut Window,
    center: Point<Pixels>,
    scale: f32,
    elapsed: f32,
    focus: (f32, f32, f32),
    reduce: bool,
) {
    let (ux, uy, amount) = focus;
    let grow = if reduce { 1.0 } else { ease_out_back(amount) };
    let pulse = if reduce {
        0.0
    } else {
        (elapsed * 5.2).sin() * 0.05 * amount
    };
    let size = (grow + pulse).max(0.0);
    if size >= 0.04 {
        let slot = point(
            center.x + px(ux * RADIUS * scale),
            center.y + px(uy * RADIUS * scale),
        );
        let heading = uy.atan2(ux).to_degrees() + 90.0;
        if let Some(path) = ellipse_path(slot, 52.0 * scale * size, None) {
            window.paint_path(path, accent_wash(heading, 0.34 * amount));
        }
        let rings = [
            (HOVER_RING * 0.5, 0.90, 0.0),
            (HOVER_RING * 0.5 + 8.0, 0.34, 0.12),
            (HOVER_RING * 0.5 + 16.0, 0.18, 0.22),
        ];
        for (radius, alpha, delay) in rings {
            let ring_t = delayed(amount, delay);
            if ring_t < 0.02 {
                continue;
            }
            let ring_size = if reduce { 1.0 } else { ease_out_back(ring_t) };
            if let Some(path) = ellipse_path(slot, radius * scale * ring_size, Some(1.35)) {
                window.paint_path(path, accent_wash(heading, alpha * ring_t));
            }
        }
    }
}

const ELLIPSE_STEPS: u8 = 48;
const ARC_STEPS: u8 = 18;

fn ellipse_path(
    center: Point<Pixels>,
    radius: f32,
    stroke: Option<f32>,
) -> Option<gpui::Path<Pixels>> {
    if radius <= 1.0 {
        return None;
    }
    let mut builder = match stroke {
        Some(width) => PathBuilder::stroke(px(width)),
        None => PathBuilder::fill(),
    };
    for step in 0..=ELLIPSE_STEPS {
        let angle = f32::from(step) / f32::from(ELLIPSE_STEPS) * 2.0 * PI;
        let point = point(
            center.x + px(radius * angle.cos()),
            center.y + px(radius * angle.sin()),
        );
        if step == 0 {
            builder.move_to(point);
        } else {
            builder.line_to(point);
        }
    }
    builder.close();
    builder.build().ok()
}

fn sweep_arc(
    center: Point<Pixels>,
    radius: f32,
    start: f32,
    span: f32,
    width: f32,
) -> Option<gpui::Path<Pixels>> {
    if radius <= 1.0 || width <= 0.0 {
        return None;
    }
    let mut builder = PathBuilder::stroke(px(width));
    for step in 0..=ARC_STEPS {
        let angle = start + span * (f32::from(step) / f32::from(ARC_STEPS));
        let point = point(
            center.x + px(radius * angle.cos()),
            center.y + px(radius * angle.sin()),
        );
        if step == 0 {
            builder.move_to(point);
        } else {
            builder.line_to(point);
        }
    }
    builder.build().ok()
}

fn paint_gradient_arc(
    window: &mut Window,
    center: Point<Pixels>,
    radius: f32,
    start: f32,
    span: f32,
    peak_alpha: f32,
    width: f32,
) {
    if peak_alpha >= 0.01 {
        let pieces = f32::from(ARC_PIECES);
        for step in 0..ARC_PIECES {
            let t = (f32::from(step) + 0.5) / pieces;
            let falloff = 1.0 - (2.0 * t - 1.0).powi(2);
            let piece_span = span / pieces * 1.35;
            let piece_start = start + span * (f32::from(step) / pieces);
            if let Some(path) = sweep_arc(center, radius, piece_start, piece_span, width) {
                window.paint_path(
                    path,
                    color::accent_at_lightness(0.68 + 0.14 * falloff).alpha(peak_alpha * falloff),
                );
            }
        }
    }
}

fn accent_wash(angle_deg: f32, alpha: f32) -> Background {
    linear_gradient(
        angle_deg,
        linear_color_stop(color::accent_at_lightness(0.82).alpha(alpha), 0.0),
        linear_color_stop(color::accent().alpha(0.0), 1.0),
    )
}

fn delayed(amount: f32, delay: f32) -> f32 {
    if delay >= 1.0 {
        0.0
    } else {
        ((amount - delay) / (1.0 - delay)).clamp(0.0, 1.0)
    }
}

fn slot_heading(slot: ActionRingSlot) -> f32 {
    let (x, y) = slot.unit_offset();
    y.atan2(x)
}

fn wrap_to_pi(delta: f32) -> f32 {
    (delta + PI).rem_euclid(2.0 * PI) - PI
}

fn lerp_angle(current: f32, target: f32, dt: f32, tau: f32) -> f32 {
    current + wrap_to_pi(target - current) * (1.0 - (-dt / tau.max(0.001)).exp())
}

fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let overshoot = 1.70158;
    1.0 + (overshoot + 1.0) * (t - 1.0).powi(3) + overshoot * (t - 1.0).powi(2)
}

fn radial_spoke(
    center: Point<Pixels>,
    inner: f32,
    outer: f32,
    angle: f32,
) -> Option<gpui::Path<Pixels>> {
    if inner <= 1.0 || outer <= inner {
        return None;
    }
    let start = point(
        center.x + px(inner * angle.cos()),
        center.y + px(inner * angle.sin()),
    );
    let end = point(
        center.x + px(outer * angle.cos()),
        center.y + px(outer * angle.sin()),
    );
    let mut builder = PathBuilder::stroke(px(1.0));
    builder.move_to(start);
    builder.line_to(end);
    builder.build().ok()
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn ease_in_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

fn smooth_towards(current: f32, target: f32, dt: f32, tau: f32) -> f32 {
    let t = 1.0 - (-dt / tau.max(0.001)).exp();
    current + (target - current) * t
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
    fn smooth_towards_approaches_without_overshoot() {
        let mut value = 0.0;
        for _ in 0..40 {
            value = smooth_towards(value, 1.0, 1.0 / 60.0, HOVER_TAU);
        }
        assert!(value > 0.95);
        assert!(value <= 1.0);
        let next = smooth_towards(value, 1.0, 1.0 / 60.0, HOVER_TAU);
        assert!(next >= value);
        assert!(next <= 1.0);
    }

    #[test]
    fn presence_expands_from_the_centre_then_holds() {
        let born = Instant::now();
        let start = presence_at(born, None, born, false);
        assert!(start.scale < 0.7);
        assert!(start.opacity < 0.2);
        let settled = presence_at(born, None, born + Duration::from_millis(500), false);
        assert!((settled.scale - 1.0).abs() < 0.02);
        assert!((settled.opacity - 1.0).abs() < 0.02);
        let closed = presence_at(born, Some(born), born + Duration::from_millis(300), false);
        assert!(closed.opacity < 0.05);
        assert!(closed.scale < 0.9);
    }

    #[test]
    fn command_slots_are_pills_that_overflow_the_hover_ring() {
        const { assert!(PILL_W > HOVER_RING) };
        const { assert!(PILL_H < HOVER_RING) };
        let origin = slot_origin(ActionRingSlot::Right, WINDOW_SIZE, RADIUS);
        let (cx, cy) = (origin.0 + PILL_W / 2.0, origin.1 + PILL_H / 2.0);
        assert!((cx - (WINDOW_SIZE / 2.0 + RADIUS)).abs() < 0.01);
        assert!((cy - WINDOW_SIZE / 2.0).abs() < 0.01);
    }

    #[test]
    fn wrap_to_pi_picks_the_short_turn() {
        assert!((wrap_to_pi(0.2) - 0.2).abs() < 0.001);
        let delta = wrap_to_pi(0.2 - 6.0);
        assert!(delta > 0.0);
        assert!(delta < PI);
        assert!(wrap_to_pi(PI + 0.2).abs() < PI);
    }

    #[test]
    fn lerp_angle_chases_without_the_long_way_around() {
        let mut angle = 6.0;
        for _ in 0..48 {
            angle = lerp_angle(angle, 0.2, 1.0 / 60.0, ARC_TAU);
        }
        assert!(wrap_to_pi(angle - 0.2).abs() < 0.05);
    }

    #[test]
    fn hover_bubble_grows_from_nothing() {
        assert!((ease_out_back(0.0)).abs() < 0.001);
        assert!((ease_out_back(1.0) - 1.0).abs() < 0.001);
        assert!(ease_out_back(0.8) > 1.0);
    }
}
