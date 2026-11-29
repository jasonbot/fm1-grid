//! macOS-only window intro/outro outro squash.
//!
//! Liquid Glass (`NSGlassEffectView`, SwiftUI `glassEffect`) is a material, not a
//! window-animation API, and SwiftUI's `KeyframeAnimator` is unavailable to a GPUI
//! view. The AppKit-native equivalent is a Core Animation `CAKeyframeAnimation`
//! on the window view's backing layer.
//!
//! AppKit pins that backing layer's `anchorPoint` to (0, 0), so every keyframe
//! composes `translate(center) * scale * translate(-center)`; that keeps the
//! squash centred on the window instead of growing from its top-left corner.
//! Each keyframe is also fitted inside the window (its larger axis shrunk to
//! 100%), so the squash keeps the rectangle's aspect ratio without clipping the
//! window content.
//!
//! The module is self-contained: delete it and the three `#[cfg(target_os =
//! "macos")]` call sites in `main.rs` to remove the effect.

use gpui_kit::{AnyWindowHandle, App, Window};
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use objc2_foundation::{NSArray, NSNumber, NSString, NSValue};
use objc2_quartz_core::{
    kCAFillModeForwards, CAKeyframeAnimation, CAMediaTiming, CATransform3D,
    NSValueCATransform3DAdditions,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

/// How long one run (in or out) takes.
const DURATION: f64 = 2.0;

/// (width multiple, height multiple) of the resting window size, outermost first.
/// The run is 1.5w/0.5h -> 1.25w/0.75h -> 1.1w/0.9h -> 1.05w/0.95h -> 1w/1h.
const KEYFRAMES: [(f64, f64); 5] = [
    (1.50, 0.50),
    (1.25, 0.75),
    (1.10, 0.90),
    (1.05, 0.95),
    (1.00, 1.00),
];

/// Fit a keyframe rectangle inside the window without changing its aspect ratio:
/// the larger axis becomes 100%, the other keeps its proportion. A keyframe that
/// already fits is left alone. `(1.5, 0.5)` becomes `(1.0, 1/3)`, so the widest
/// squash fills the width instead of spilling past the window edges.
fn fit_inside(width: f64, height: f64) -> (f64, f64) {
    let shrink = width.max(height).max(1.0);
    (width / shrink, height / shrink)
}

#[derive(Clone, Copy)]
pub(crate) enum Direction {
    /// Squash into the resting size when the window appears.
    In,
    /// Run the keyframes backwards; the caller closes or quits when it ends.
    Out,
}

/// Play one run on `window`'s content layer. No-op on a missing/exotic handle.
pub(crate) fn play(window: &Window, direction: Direction) {
    // Fully qualified: `Window` also has an inherent `window_handle` returning
    // GPUI's handle, not the raw AppKit one.
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: GPUI's AppKit handle is the live NSView backing this Window for as
    // long as the Window is alive.
    let view = unsafe { &*handle.ns_view.as_ptr().cast::<NSView>() };
    let Some(layer) = view.layer() else {
        return;
    };

    let bounds = layer.bounds();
    let center_x = bounds.size.width / 2.0;
    let center_y = bounds.size.height / 2.0;
    let keyframes: Vec<(f64, f64)> = match direction {
        Direction::In => KEYFRAMES.to_vec(),
        Direction::Out => KEYFRAMES.iter().rev().copied().collect(),
    };

    let values: Vec<Retained<NSValue>> = keyframes
        .iter()
        .map(|&(sx, sy)| {
            let (sx, sy) = fit_inside(sx, sy);
            unsafe {
                let transform = CATransform3D::new_translation(center_x, center_y, 0.0)
                    .scale(sx, sy, 1.0)
                    .translate(-center_x, -center_y, 0.0);
                NSValue::valueWithCATransform3D(transform)
            }
        })
        .collect();
    let values = NSArray::from_retained_slice(&values);
    // SAFETY: every element is an NSValue carrying a CATransform3D, and the
    // untyped NSArray only erases that element type.
    let values: Retained<NSArray> = unsafe { Retained::cast_unchecked(values) };

    let key_times: Vec<Retained<NSNumber>> = (0..keyframes.len())
        .map(|i| NSNumber::new_f64(i as f64 / (keyframes.len() - 1) as f64))
        .collect();

    let animation =
        CAKeyframeAnimation::animationWithKeyPath(Some(&NSString::from_str("transform")));
    // SAFETY: `values` is an NSArray of NSValue objects, as Core Animation expects.
    unsafe { animation.setValues(Some(&values)) };
    animation.setKeyTimes(Some(&NSArray::from_retained_slice(&key_times)));
    animation.setDuration(DURATION);
    // Hold the final frame so the outro stays squashed until the window is gone;
    // the intro's final frame is identity, so holding it is harmless.
    // SAFETY: reading Core Animation's immutable fill-mode constant.
    unsafe { animation.setFillMode(kCAFillModeForwards) };
    animation.setRemovedOnCompletion(false);

    // A second run replaces the first instead of stacking keyframes.
    layer.addAnimation_forKey(&animation, Some(&NSString::from_str("fm1-window-jiggle")));
}

/// Wire the intro/outro into the window lifecycle. The shared flag makes the
/// quit action and the red close button play the outro once, not twice.
pub(crate) fn install(cx: &mut App, window: AnyWindowHandle) {
    let outro_played = Arc::new(AtomicBool::new(false));

    let quit_flag = Arc::clone(&outro_played);
    cx.on_action(move |_: &crate::Quit, cx| {
        // A second Cmd+Q while the outro runs means "now".
        if quit_flag.swap(true, Ordering::SeqCst) {
            cx.quit();
            return;
        }
        let _ = window.update(cx, |_, window, _| play(window, Direction::Out));
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_secs_f64(DURATION))
                .await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });

    let close_flag = Arc::clone(&outro_played);
    let _ = window.update(cx, |_, window, cx| {
        window.on_window_should_close(cx, move |window, cx| {
            // Let a second close click through immediately.
            if close_flag.swap(true, Ordering::SeqCst) {
                return true;
            }
            play(window, Direction::Out);
            // Inherent call: `HasWindowHandle` is in scope for `play`, and its
            // `&mut H` blanket impl would otherwise win and return a raw handle.
            let window = Window::window_handle(window);
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_secs_f64(DURATION))
                    .await;
                // Removal fires on_window_closed, which quits the app.
                cx.update(|cx| {
                    window
                        .update(cx, |_, window, _| window.remove_window())
                        .ok();
                });
            })
            .detach();
            // Cancel this close: the task above removes the window after the run.
            false
        });
    });
}
