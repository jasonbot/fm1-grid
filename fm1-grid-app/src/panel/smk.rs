//! The SMK-37 front panel: 37 keys, 16 pads, four faders, two wheels, eight knobs
//! and 18 buttons, drawn with absolutely positioned elements on fixed geometry. The
//! dispatch and the FM-1 panel live in [`super`].

use super::*;
use crate::app::SmkDrag;
use fm1_soc::smk::{ANALOG_MOD, ANALOG_PITCH, BTN0, BUTTONS};

// ---- SMK-37 panel ----------------------------------------------------------
/// The SMK-37 panel's height above its keybed: wheels, knobs, pads, faders, buttons.
const SMK_CONTROLS_H: f32 = 248.0;
/// The left column (wheels, six buttons) and the right column (faders, twelve buttons).
const SMK_COL_A_W: f32 = 190.0;
const SMK_COL_C_W: f32 = 210.0;
const SMK_COL_GAP: f32 = 16.0;
const SMK_KNOB_GAP: f32 = 6.0;
const SMK_PAD_GAP: f32 = 6.0;
const SMK_PAD_ROW_GAP: f32 = 8.0;
const SMK_KNOB_TOP: f32 = 28.0;
const SMK_PAD_TOP: f32 = 64.0;
const SMK_PAD_H: f32 = 44.0;
const SMK_FADER_TOP: f32 = 28.0;
const SMK_FADER_LEN: f32 = 150.0;
const SMK_FADER_SLOT_W: f32 = 52.0;
const SMK_WHEEL_TOP: f32 = 28.0;
const SMK_WHEEL_W: f32 = 40.0;
const SMK_WHEEL_H: f32 = 110.0;
const SMK_WHEEL_HANDLE: f32 = 26.0;
const SMK_BUTTON_H: f32 = 22.0;
/// The SMK-37's buttons are narrower than the FM-1's, so they keep tighter padding
/// and gap to leave room for the key hint beside the label.
const SMK_BUTTON_PAD_X: f32 = 4.0;
const SMK_BUTTON_GAP: f32 = 4.0;
const SMK_BUTTON_LEFT_TOP: f32 = 150.0;
const SMK_BUTTON_RIGHT_TOP: f32 = 172.0;
/// The wheel readings at their ends (fm1-to-smk37 docs/01 6.5): pitch 640 top to
/// 445 bottom around its 535 rest, mod 474 top to 629 bottom.
const SMK_PITCH_TOP: f32 = 640.0;
const SMK_PITCH_RANGE: f32 = 195.0;
const SMK_MOD_TOP: f32 = 474.0;
const SMK_MOD_RANGE: f32 = 155.0;

/// The SMK-37 panel's column geometry at panel width `w`.
struct SmkGeometry {
    left: f32,
    right: f32,
    col_b_x: f32,
    col_b_w: f32,
    col_c_x: f32,
    knob_w: f32,
    pad_w: f32,
}

fn smk_geometry(w: f32) -> SmkGeometry {
    let left = PANEL_SIDE_MARGIN;
    let right = w - PANEL_SIDE_MARGIN;
    let col_c_x = right - SMK_COL_C_W;
    let col_b_x = left + SMK_COL_A_W + SMK_COL_GAP;
    let col_b_w = (col_c_x - SMK_COL_GAP - col_b_x).max(140.0);
    SmkGeometry {
        left,
        right,
        col_b_x,
        col_b_w,
        col_c_x,
        knob_w: ((col_b_w - SMK_KNOB_GAP * 7.0) / 8.0).max(20.0),
        pad_w: ((col_b_w - SMK_PAD_GAP * 7.0) / 8.0).max(16.0),
    }
}

/// A fader's slot: x, top and travel length.
fn smk_fader_rect(i: usize, w: f32) -> (f32, f32, f32) {
    (smk_geometry(w).col_c_x + i as f32 * (SMK_COL_C_W / 4.0), SMK_FADER_TOP, SMK_FADER_LEN)
}

/// A wheel's rect: x, top and height.
fn smk_wheel_rect(which: usize) -> (f32, f32, f32) {
    (PANEL_SIDE_MARGIN + which as f32 * 48.0, SMK_WHEEL_TOP, SMK_WHEEL_H)
}

/// The SMK-37's keybed, C3..C6: the 22 white keys left to right, and the 15 black
/// keys as (id, index of the white key they sit after).
const SMK_WHITE_KEYS: [u8; 22] =
    [0, 2, 4, 5, 7, 9, 11, 12, 14, 16, 17, 19, 21, 23, 24, 26, 28, 29, 31, 33, 35, 36];
const SMK_BLACK_KEYS: [(u8, usize); 15] = [
    (1, 0),
    (3, 1),
    (6, 3),
    (8, 4),
    (10, 5),
    (13, 7),
    (15, 8),
    (18, 10),
    (20, 11),
    (22, 12),
    (25, 14),
    (27, 15),
    (30, 17),
    (32, 18),
    (34, 19),
];
/// The note name of each SMK-37 key id (0 = C3 .. 36 = C6).
const SMK_NOTE_NAMES: [&str; 37] = [
    "C3", "C#3", "D3", "D#3", "E3", "F3", "F#3", "G3", "G#3", "A3", "A#3", "B3", "C4", "C#4", "D4", "D#4",
    "E4", "F4", "F#4", "G4", "G#4", "A4", "A#4", "B4", "C5", "C#5", "D5", "D#5", "E5", "F5", "F#5", "G5",
    "G#5", "A5", "A#5", "B5", "C6",
];

/// The computer key that plays an SMK-37 key, if it has one (the FM-1's C4..F5 map
/// onto the SMK's C4..F5, ids 12..29).
fn smk_key_hint(id: u8) -> &'static str {
    let fm1 = id as usize + 9;
    if (14..=40).contains(&fm1) {
        panel_key_hint(fm1 as u8)
    } else {
        ""
    }
}

impl GridApp {
    /// The SMK-37's on-screen panel: pitch and mod wheels, K1..K8 knobs, four
    /// faders, 16 pads, the 18 buttons and the 37-key keybed (C3..C6). The wheels,
    /// faders and pads take the mouse (a drag follows the pointer across the panel);
    /// the knobs turn with their −/+ ends or the mouse wheel; the firmware's button
    /// LEDs and pad colours light them. The SMK-37's buttons, pads and faders have no
    /// computer keys.
    pub(super) fn smk_control_display(&mut self, cx: &mut Context<Self>, compact: bool) -> impl IntoElement {
        let key_height = if compact {
            KEY_HEIGHT - KEY_COMPACT_LOSS
        } else {
            KEY_HEIGHT
        };
        let panel_h = SMK_CONTROLS_H + key_height;
        let w = self.panel_width.clamp(PANEL_MIN_W, PANEL_MAX_W);
        let g = smk_geometry(w);
        let visualia = (self.theme_id == crate::theme::VISUALIA).then(|| {
            crate::themes::visualia::panel(
                crate::themes::accent(&self.accent),
                cx.theme().is_dark(),
            )
        });
        let colors = panel_colors(cx.theme(), visualia);
        let mono = cx.theme().mono_font_family.clone();
        let app = cx.entity().clone();

        let mut panel = div()
            .id("smk-panel")
            .test_support()
            .relative()
            .w_full()
            .max_w(px(PANEL_MAX_W))
            .h(px(panel_h))
            .rounded(px(PANEL_RADIUS))
            .overflow_hidden()
            .bg(colors.bed)
            .on_prepaint(move |bounds, _, cx| {
                let width: f32 = bounds.size.width.into();
                let origin: (f32, f32) = (bounds.origin.x.into(), bounds.origin.y.into());
                app.update(cx, |this, cx| {
                    let mut dirty = false;
                    if (this.panel_width - width).abs() > PANEL_WIDTH_EPSILON {
                        this.panel_width = width;
                        dirty = true;
                    }
                    if this.panel_origin != origin {
                        this.panel_origin = origin;
                    }
                    if dirty {
                        cx.notify();
                    }
                });
            })
            // A drag on a fader or wheel follows the pointer across the panel.
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.smk_drag.is_some() {
                    let y = f32::from(event.position.y) - this.panel_origin.1;
                    this.smk_drag_to(y);
                    cx.notify();
                }
            }))
            .child(
                div()
                    .absolute()
                    .left(px(g.left))
                    .right(px(g.left))
                    .top(px(PANEL_HEADER_TOP))
                    .text_size(px(PANEL_HEADER_SIZE))
                    .text_color(colors.silk_dim)
                    .child("SMK-37 PANEL"),
            );

        // Pitch and mod wheels, far left.
        panel = panel.child(self.smk_wheel(cx, 0, "PITCH", SmkDrag::Pitch, &colors));
        panel = panel.child(self.smk_wheel(cx, 1, "MOD", SmkDrag::Mod, &colors));

        // K1..K8 across the middle column.
        for i in 0..8u32 {
            let x = g.col_b_x + i as f32 * (g.knob_w + SMK_KNOB_GAP);
            panel = panel.child(self.turn_group(
                cx,
                x,
                SMK_KNOB_TOP,
                g.knob_w,
                100 + i,
                &format!("K{}", i + 1),
                KnobTarget::Enc(i as u8),
                &colors,
            ));
        }

        // 16 pads, two rows of eight, under the knobs.
        for p in 0..16usize {
            let x = g.col_b_x + (p % 8) as f32 * (g.pad_w + SMK_PAD_GAP);
            let y = SMK_PAD_TOP + (p / 8) as f32 * (SMK_PAD_H + SMK_PAD_ROW_GAP);
            panel = panel.child(self.smk_pad(cx, p, x, y, g.pad_w, &colors));
        }

        // The four faders down the right column.
        for i in 0..4usize {
            let (x, top, len) = smk_fader_rect(i, w);
            panel = panel.child(self.smk_fader(cx, i, x, top, len, &colors));
        }

        // Left buttons: KNOB BANK / FADER BANK, < / >, OCTAVE− / OCTAVE+.
        let left_btn_w = (SMK_COL_A_W - 4.0) / 2.0;
        for i in 0..6usize {
            let x = g.left + (i % 2) as f32 * (left_btn_w + 4.0);
            let y = SMK_BUTTON_LEFT_TOP + (i / 2) as f32 * (SMK_BUTTON_H + 4.0);
            panel = panel.child(self.smk_button(cx, i, x, y, left_btn_w, &mono, &colors));
        }

        // Right buttons: ARP..BT over PATCH..SEQ REC, under the pads (the right
        // column is the faders').
        let right_btn_w = (g.col_b_w - 5.0 * 4.0) / 6.0;
        for i in 0..12usize {
            let x = g.col_b_x + (i % 6) as f32 * (right_btn_w + 4.0);
            let y = SMK_BUTTON_RIGHT_TOP + (i / 6) as f32 * (SMK_BUTTON_H + 4.0);
            panel = panel.child(self.smk_button(cx, 6 + i, x, y, right_btn_w, &mono, &colors));
        }

        // The 37-key keybed, C3..C6.
        let key_left = g.left;
        let key_right = g.right;
        let key_bottom = panel_h - KEY_MARGIN;
        let key_top = key_bottom - key_height;
        let white_width = (key_right - key_left) / SMK_WHITE_KEYS.len() as f32;
        panel = panel.child(
            div()
                .absolute()
                .left(px(key_left))
                .top(px(key_top))
                .w(px(key_right - key_left))
                .h(px(key_height))
                .flex()
                .flex_row()
                .gap(px(KEY_ROW_GAP))
                .children(
                    SMK_WHITE_KEYS
                        .iter()
                        .map(|&id| self.smk_white_key(cx, id, &colors)),
                ),
        );
        let black_height = key_height * BLACK_KEY_HEIGHT_FRAC;
        for &(id, after) in SMK_BLACK_KEYS.iter() {
            let center_x = key_left + (after as f32 + 1.0) * white_width;
            let width = white_width * BLACK_KEY_WIDTH_FRAC;
            panel = panel.child(self.smk_black_key(
                cx,
                id,
                center_x - width / 2.0,
                key_top,
                width,
                black_height,
                &colors,
            ));
        }

        div().w_full().flex().justify_center().child(panel)
    }

    /// Move the dragged fader or wheel to the panel-local pointer `y`.
    fn smk_drag_to(&mut self, y: f32) {
        let Some(drag) = self.smk_drag else { return };
        let w = self.panel_width.clamp(PANEL_MIN_W, PANEL_MAX_W);
        match drag {
            SmkDrag::Fader(i) => {
                let (_, top, len) = smk_fader_rect(i, w);
                let t = (1.0 - (y - top) / len).clamp(0.0, 1.0);
                self.set_smk_analog(16 + i as u8, (t * 1023.0).round() as u16);
            }
            SmkDrag::Pitch => {
                let (_, top, h) = smk_wheel_rect(0);
                let t = ((y - top) / h).clamp(0.0, 1.0);
                self.set_smk_analog(ANALOG_PITCH, (SMK_PITCH_TOP - t * SMK_PITCH_RANGE).round() as u16);
            }
            SmkDrag::Mod => {
                let (_, top, h) = smk_wheel_rect(1);
                let t = ((y - top) / h).clamp(0.0, 1.0);
                self.set_smk_analog(ANALOG_MOD, (SMK_MOD_TOP + t * SMK_MOD_RANGE).round() as u16);
            }
        }
    }

    /// An SMK-37 pitch or mod wheel: a vertical track with a handle the mouse drags.
    fn smk_wheel(
        &self,
        cx: &mut Context<Self>,
        which: usize,
        label: &str,
        drag: SmkDrag,
        colors: &PanelColors,
    ) -> impl IntoElement {
        let (x, top, h) = smk_wheel_rect(which);
        let value = self.smk_analog(if which == 0 { ANALOG_PITCH } else { ANALOG_MOD });
        let t = if which == 0 {
            (SMK_PITCH_TOP - value as f32) / SMK_PITCH_RANGE
        } else {
            (value as f32 - SMK_MOD_TOP) / SMK_MOD_RANGE
        }
        .clamp(0.0, 1.0);
        let (track, edge, silk, silk_dim) =
            (colors.led_off, colors.button_edge, colors.silk, colors.silk_dim);
        div()
            .id(("smk-wheel", which))
            .test_support()
            .absolute()
            .left(px(x))
            .top(px(top))
            .w(px(SMK_WHEEL_W))
            .h(px(h))
            .rounded(px(4.0))
            .bg(sunken_fill(track))
            .border_1()
            .border_color(edge)
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.smk_drag = Some(drag);
                    let y = f32::from(event.position.y) - this.panel_origin.1;
                    this.smk_drag_to(y);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(3.0))
                    .right(px(3.0))
                    .top(px(t * (h - SMK_WHEEL_HANDLE)))
                    .h(px(SMK_WHEEL_HANDLE))
                    .rounded(px(3.0))
                    .bg(raised_fill(silk)),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(-13.0))
                    .flex()
                    .justify_center()
                    .text_size(px(9.0))
                    .text_color(silk_dim)
                    .child(label.to_string()),
            )
    }

    /// An SMK-37 fader: a vertical slot with a cap the mouse drags.
    fn smk_fader(
        &self,
        cx: &mut Context<Self>,
        i: usize,
        x: f32,
        top: f32,
        len: f32,
        colors: &PanelColors,
    ) -> impl IntoElement {
        let t = (self.smk_analog(16 + i as u8) as f32 / 1023.0).clamp(0.0, 1.0);
        let (slot, edge, cap, silk_dim) =
            (colors.button, colors.button_edge, colors.silk, colors.silk_dim);
        div()
            .id(("smk-fader", i))
            .test_support()
            .absolute()
            .left(px(x))
            .top(px(top))
            .w(px(SMK_FADER_SLOT_W))
            .h(px(len))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.smk_drag = Some(SmkDrag::Fader(i));
                    let y = f32::from(event.position.y) - this.panel_origin.1;
                    this.smk_drag_to(y);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(px((SMK_FADER_SLOT_W - 8.0) / 2.0))
                    .top_0()
                    .w(px(8.0))
                    .h(px(len))
                    .rounded(px(4.0))
                    .bg(sunken_fill(slot))
                    .border_1()
                    .border_color(edge),
            )
            .child(
                div()
                    .absolute()
                    .left(px((SMK_FADER_SLOT_W - 34.0) / 2.0))
                    .top(px((1.0 - t) * (len - 18.0)))
                    .w(px(34.0))
                    .h(px(18.0))
                    .rounded(px(4.0))
                    .bg(raised_fill(cap))
                    .border_1()
                    .border_color(edge)
                    // The grip line across the cap, as a real fader has.
                    .child(
                        div()
                            .absolute()
                            .left(px(4.0))
                            .right(px(4.0))
                            .top(px(8.0))
                            .h(px(2.0))
                            .rounded(px(1.0))
                            .bg(edge),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(len + 2.0))
                    .flex()
                    .justify_center()
                    .text_size(px(9.0))
                    .text_color(silk_dim)
                    .child(format!("F{}", i + 1)),
            )
    }

    /// An SMK-37 pad: its firmware LED colour, pressed with the mouse (analog force).
    fn smk_pad(
        &self,
        cx: &mut Context<Self>,
        p: usize,
        x: f32,
        y: f32,
        width: f32,
        colors: &PanelColors,
    ) -> impl IntoElement {
        let color = self.smk_pad_colors[p];
        let on = color != 0;
        let pressed = self.smk_pad_held(p);
        let face: Rgba = if on { rgb(color) } else { colors.button.into() };
        let edge: Rgba = if pressed {
            colors.lit.into()
        } else if on {
            rgb(color)
        } else {
            colors.button_edge.into()
        };
        let lip: Rgba = if on { rgb(color) } else { colors.led_off.into() };
        div()
            .id(("smk-pad", p))
            .test_support()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(SMK_PAD_H))
            .rounded(px(6.0))
            .bg(face)
            .border_1()
            .border_color(edge)
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.smk_pad_press(p, true);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(6.0))
                    .right(px(6.0))
                    .bottom(px(6.0))
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .bg(lip),
            )
    }

    /// An SMK-37 button: its printed name, its computer-key hint, its LED (lit by the
    /// firmware or a press).
    fn smk_button(
        &self,
        cx: &mut Context<Self>,
        index: usize,
        x: f32,
        y: f32,
        width: f32,
        mono: &SharedString,
        colors: &PanelColors,
    ) -> impl IntoElement {
        let id = BTN0 + index as u8;
        let label = BUTTONS[index].1;
        let hint = fm1_performer::keys::smk_button_hint(index);
        let lit = self.smk_leds[index] > LED_LIT_THRESHOLD || self.smk_down(id);
        let fill = if lit {
            mix_hsla(colors.button, colors.amber, BUTTON_TINT_MIX)
        } else {
            colors.button
        };
        let ink = if lit { colors.lit_label } else { colors.silk };
        let hint_color = if lit { colors.lit_hint } else { colors.silk_dim };
        let mono = mono.clone();
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(SMK_BUTTON_H))
            .id(("smk-btn", index))
            .test_support()
            .rounded(px(BUTTON_RADIUS))
            .overflow_hidden()
            .bg(fill)
            .border_1()
            .border_color(if lit { colors.amber } else { colors.button_edge })
            .flex()
            .flex_row()
            .items_center()
            .gap(px(SMK_BUTTON_GAP))
            .px(px(SMK_BUTTON_PAD_X))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.smk_press(id);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w(px(BUTTON_LED_SIZE))
                    .h(px(BUTTON_LED_SIZE))
                    .rounded_full()
                    .flex_none()
                    .bg(if lit { colors.amber } else { colors.led_off })
                    .border_1()
                    .border_color(colors.button_edge),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(BUTTON_LABEL_SIZE))
                    .text_color(ink)
                    .child(label.to_string()),
            )
            .child(
                div()
                    .ml_auto()
                    .text_size(px(BUTTON_HINT_SIZE))
                    .font_family(mono)
                    .text_color(hint_color)
                    .child(hint.to_string()),
            )
    }

    /// An SMK-37 white key: pressed from the keyboard, MIDI or mouse; note name and
    /// the computer key that plays it.
    fn smk_white_key(
        &self,
        cx: &mut Context<Self>,
        id: u8,
        colors: &PanelColors,
    ) -> impl IntoElement {
        let pressed = self.smk_down(id);
        let fill = if pressed { colors.lit } else { colors.white };
        let ink = if pressed { colors.lit_label } else { colors.white_ink };
        let note_ink = if pressed { colors.lit_hint } else { colors.white_note };
        let note = SMK_NOTE_NAMES[id as usize];
        let hint = smk_key_hint(id);
        let note_top = KEY_LABEL_TOP + WHITE_HINT_SIZE + KEY_LABEL_GAP;
        div()
            .id(("smk-key", id as usize))
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .rounded(px(KEY_RADIUS))
            .bg(fill)
            .border_1()
            .border_color(colors.white_edge)
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.smk_press(id);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(KEY_LABEL_TOP))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(WHITE_HINT_SIZE))
                            .text_color(ink)
                            .child(hint),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(note_top))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(KEY_NOTE_SIZE))
                            .text_color(note_ink)
                            .child(note),
                    ),
            )
            .child(key_strip(fill, pressed, WHITE_KEY_DEPTH, colors.dark))
    }

    /// An SMK-37 black key.
    #[allow(clippy::too_many_arguments)]
    fn smk_black_key(
        &self,
        cx: &mut Context<Self>,
        id: u8,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        colors: &PanelColors,
    ) -> impl IntoElement {
        let pressed = self.smk_down(id);
        let fill = if pressed { colors.lit } else { colors.black };
        let ink = if pressed { colors.lit_label } else { colors.black_ink };
        let hint = smk_key_hint(id);
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(height))
            .id(("smk-key", id as usize))
            .rounded(px(KEY_RADIUS))
            .bg(fill)
            .border_1()
            .border_color(colors.black_edge)
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.smk_press(id);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(
                div()
                    .size_full()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(KEY_LABEL_TOP))
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .text_size(px(BLACK_HINT_SIZE))
                                    .text_color(ink)
                                    .child(hint),
                            ),
                    )
                    .child(key_strip(fill, pressed, BLACK_KEY_DEPTH, colors.dark)),
            )
    }
}
