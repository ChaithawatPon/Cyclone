//! The Wheel: a borderless, non-activating panel that draws one slice per target format.
//! It only displays. The caller passes the cursor point to `hover`.
#![allow(dead_code)] // wired into main by the Shift-drag monitor issue

use std::cell::{Cell, RefCell};
use std::f64::consts::TAU;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSColor, NSFont, NSFontAttributeName,
    NSForegroundColorAttributeName, NSPanel, NSStringDrawing, NSView,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

use crate::formats::Kind;

/// Inside this radius the cursor picks no slice (dead zone).
pub const INNER: f64 = 52.0;
/// Outside this radius the cursor picks no slice.
pub const OUTER: f64 = 140.0;
/// Popup-menu window level, above normal and floating windows.
const POPUP_LEVEL: isize = 101;

/// Index of the slice under `point`, or `None` in the dead zone or outside the ring.
/// Slice 0 is centred at 12 o'clock; indices grow clockwise. Coordinates are y-up (AppKit screen).
pub fn slice_at(center: (f64, f64), point: (f64, f64), slices: usize) -> Option<usize> {
    let (dx, dy) = (point.0 - center.0, point.1 - center.1);
    let dist = dx.hypot(dy);
    if slices == 0 || !(INNER..=OUTER).contains(&dist) {
        return None;
    }
    let step = TAU / slices as f64;
    let angle = dx.atan2(dy).rem_euclid(TAU); // clockwise from top
    Some(((angle + step / 2.0) / step) as usize % slices)
}

#[derive(Default)]
struct Ivars {
    targets: RefCell<Vec<Kind>>,
    hovered: Cell<Option<usize>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct WheelView;

    impl WheelView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.draw();
        }
    }
);

impl WheelView {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    fn draw(&self) {
        let targets = self.ivars().targets.borrow();
        let n = targets.len();
        if n == 0 {
            return;
        }
        let c = NSPoint::new(OUTER, OUTER);
        let step = 360.0 / n as f64;
        for (i, kind) in targets.iter().enumerate() {
            let hot = self.ivars().hovered.get() == Some(i);
            // Slice i spans clockwise-from-top [i-0.5, i+0.5]*step; AppKit arcs use counter-clockwise from +x.
            let (start, end) = (90.0 - (i as f64 - 0.5) * step, 90.0 - (i as f64 + 0.5) * step);
            let outer = if hot { OUTER } else { OUTER - 8.0 };
            let path = NSBezierPath::bezierPath();
            path.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(c, outer, start, end, true);
            path.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(c, INNER, end, start, false);
            path.closePath();
            color(*kind, if hot { 0.95 } else { 0.6 }).setFill();
            path.fill();
            NSColor::whiteColor().setStroke();
            path.stroke();

            let mid = (90.0 - i as f64 * step).to_radians();
            let r = (INNER + outer) / 2.0;
            draw_label(kind.label(), NSPoint::new(c.x + r * mid.cos(), c.y + r * mid.sin()));
        }
    }
}

/// Stable per-kind colour, hue taken from the label text.
fn color(kind: Kind, alpha: f64) -> Retained<NSColor> {
    let hue = kind.label().bytes().map(u32::from).sum::<u32>() % 360;
    NSColor::colorWithHue_saturation_brightness_alpha(hue as f64 / 360.0, 0.6, 0.85, alpha)
}

fn draw_label(text: &str, center: NSPoint) {
    let s = NSString::from_str(text);
    let font = NSFont::boldSystemFontOfSize(13.0);
    let white = NSColor::whiteColor();
    let attrs: Retained<NSDictionary<NSString, AnyObject>> = unsafe {
        NSDictionary::from_slices(
            &[NSFontAttributeName, NSForegroundColorAttributeName],
            &[font.as_ref() as &AnyObject, white.as_ref() as &AnyObject],
        )
    };
    unsafe {
        let size: NSSize = s.sizeWithAttributes(Some(&attrs));
        s.drawAtPoint_withAttributes(
            NSPoint::new(center.x - size.width / 2.0, center.y - size.height / 2.0),
            Some(&attrs),
        );
    }
}

/// Borderless non-activating floating panel holding the wheel view.
pub struct Wheel {
    panel: Retained<NSPanel>,
    view: Retained<WheelView>,
    center: Cell<(f64, f64)>,
}

impl Wheel {
    /// Build the hidden panel. Call once on the main thread.
    pub fn new(mtm: MainThreadMarker) -> Wheel {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(OUTER * 2.0, OUTER * 2.0));
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            frame,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setLevel(POPUP_LEVEL);
        panel.setOpaque(false);
        panel.setHasShadow(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setIgnoresMouseEvents(true);
        panel.setHidesOnDeactivate(false);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Transient,
        );
        let view = WheelView::new(mtm, frame);
        panel.setContentView(Some(&view));
        Wheel { panel, view, center: Cell::new((0.0, 0.0)) }
    }

    /// Show the wheel centred on `center` (screen coords, y-up), slices in the order given.
    pub fn show(&self, center: (f64, f64), targets: &[Kind]) {
        self.center.set(center);
        *self.view.ivars().targets.borrow_mut() = targets.to_vec();
        self.view.ivars().hovered.set(None);
        self.panel.setFrameOrigin(NSPoint::new(center.0 - OUTER, center.1 - OUTER));
        self.view.setNeedsDisplay(true);
        self.panel.orderFrontRegardless(); // never makes Cyclone active, Finder keeps focus
    }

    /// Highlight and return the slice under `point` (screen coords).
    pub fn hover(&self, point: (f64, f64)) -> Option<Kind> {
        let targets = self.view.ivars().targets.borrow();
        let i = slice_at(self.center.get(), point, targets.len());
        if self.view.ivars().hovered.replace(i) != i {
            self.view.setNeedsDisplay(true);
        }
        i.map(|i| targets[i])
    }

    /// Hide the wheel.
    pub fn hide(&self) {
        self.panel.orderOut(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: (f64, f64) = (500.0, 500.0);
    fn at(deg_cw_from_top: f64, r: f64) -> (f64, f64) {
        let a = deg_cw_from_top.to_radians();
        (C.0 + r * a.sin(), C.1 + r * a.cos())
    }

    #[test]
    fn dead_zone_and_outer_radius() {
        assert_eq!(slice_at(C, C, 3), None);
        assert_eq!(slice_at(C, at(0.0, INNER - 1.0), 3), None);
        assert_eq!(slice_at(C, at(0.0, OUTER + 1.0), 3), None);
        assert_eq!(slice_at(C, at(0.0, OUTER), 3), Some(0));
        assert_eq!(slice_at(C, at(0.0, 100.0), 0), None);
    }

    #[test]
    fn each_slice_clockwise_from_top() {
        for i in 0..4 {
            assert_eq!(slice_at(C, at(i as f64 * 90.0, 100.0), 4), Some(i));
        }
        assert_eq!(slice_at(C, at(90.0, 100.0), 4), Some(1)); // right of centre
    }

    #[test]
    fn wraps_around_top() {
        assert_eq!(slice_at(C, at(350.0, 100.0), 3), Some(0));
        assert_eq!(slice_at(C, at(10.0, 100.0), 3), Some(0));
        assert_eq!(slice_at(C, at(100.0, 100.0), 1), Some(0));
    }
}
