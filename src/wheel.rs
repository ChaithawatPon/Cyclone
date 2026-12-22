//! The Wheel: a borderless, non-activating panel that draws one slice per target format.
//! It only displays. The caller passes the cursor point to `hover`.

use std::cell::{Cell, RefCell};
use std::f64::consts::TAU;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::time::Instant;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSBitmapImageFileType, NSColor, NSFont, NSFontAttributeName,
    NSForegroundColorAttributeName, NSPanel, NSStringDrawing, NSView,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString, NSTimer};

use crate::formats::Kind;
use crate::icons;

/// Inside this radius the cursor picks no slice (dead zone).
pub const INNER: f64 = 52.0;
/// Outside this radius the cursor picks no slice.
pub const OUTER: f64 = 140.0;
/// Room around the ring for the dark disc and the grown slice.
const MARGIN: f64 = 12.0;
/// Half the panel size; the wheel is drawn around (HALF, HALF).
const HALF: f64 = OUTER + MARGIN;
/// The pop-in (scale and fade) lasts this long, in seconds.
const POP_SECS: f64 = 0.12;
/// The pulse ring lasts this long, in seconds.
const PULSE_SECS: f64 = 0.35;
/// Icon size in points, and how far its centre sits outside / the label inside the slice middle.
const ICON_SIZE: f64 = 26.0;
const ICON_OFFSET: f64 = 18.0;
const LABEL_OFFSET: f64 = 16.0;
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

/// (scale, alpha) of the pop-in `elapsed` seconds after the wheel opened.
fn pop(elapsed: f64) -> (f64, f64) {
    let t = (elapsed / POP_SECS).clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - t) * (1.0 - t);
    // Never fully transparent: if the fade timer cannot run, the wheel is still visible.
    (0.8 + 0.2 * ease, 0.3 + 0.7 * ease)
}

/// (radius, alpha) of the pulse ring, or `None` once it is over.
fn pulse(elapsed: f64) -> Option<(f64, f64)> {
    let t = elapsed / PULSE_SECS;
    (0.0..1.0).contains(&t).then(|| (60.0 + 90.0 * t, 0.9 * (1.0 - t)))
}

/// What the centre shows while idle: the file name, or the count for several files.
pub fn title_for(files: &[PathBuf]) -> String {
    match files {
        [one] => one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        many => format!("{} files", many.len()),
    }
}

/// `text` cut to `max` characters with an ellipsis, so it fits in the centre.
fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    format!("{}…", text.chars().take(max - 1).collect::<String>())
}

#[derive(Default)]
struct Ivars {
    targets: RefCell<Vec<Kind>>,
    hovered: Cell<Option<usize>>,
    title: RefCell<String>,
    shown_at: Cell<Option<Instant>>,
}

impl Ivars {
    fn elapsed(&self) -> f64 {
        self.shown_at.get().map_or(f64::MAX, |t| t.elapsed().as_secs_f64())
    }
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
        let iv = self.ivars();
        let targets = iv.targets.borrow();
        let n = targets.len();
        if n == 0 {
            return;
        }
        let elapsed = iv.elapsed();
        let (scale, _) = pop(elapsed);
        let c = NSPoint::new(HALF, HALF);
        let hovered = iv.hovered.get();

        // Dark glass disc with a pale edge: stands out on light and dark windows alike.
        let disc_r = (OUTER + 8.0) * scale;
        let disc = NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
            NSPoint::new(c.x - disc_r, c.y - disc_r),
            NSSize::new(disc_r * 2.0, disc_r * 2.0),
        ));
        NSColor::colorWithSRGBRed_green_blue_alpha(0.08, 0.09, 0.11, 0.78).setFill();
        disc.fill();
        NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.35).setStroke();
        disc.setLineWidth(1.5);
        disc.stroke();

        let step = 360.0 / n as f64;
        for (i, kind) in targets.iter().enumerate() {
            let hot = hovered == Some(i);
            // Slice i spans clockwise-from-top [i-0.5, i+0.5]*step; AppKit arcs use counter-clockwise from +x.
            let (start, end) = (90.0 - (i as f64 - 0.5) * step, 90.0 - (i as f64 + 0.5) * step);
            let outer = (if hot { OUTER } else { OUTER - 8.0 }) * scale;
            let inner = INNER * scale;
            let path = NSBezierPath::bezierPath();
            path.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(c, outer, start, end, true);
            path.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(c, inner, end, start, false);
            path.closePath();
            color(*kind, hot).setFill();
            path.fill();
            NSColor::whiteColor().setStroke();
            path.setLineWidth(if hot { 3.0 } else { 2.0 });
            path.stroke();

            // Icon on the outer side of the slice, the label below it on the inner side.
            let mid = (90.0 - i as f64 * step).to_radians();
            let (dir_x, dir_y) = (mid.cos(), mid.sin());
            let r = (inner + outer) / 2.0;
            let icon_r = r + ICON_OFFSET * scale;
            icons::draw(*kind, NSPoint::new(c.x + icon_r * dir_x, c.y + icon_r * dir_y), ICON_SIZE * scale);
            let label_r = r - LABEL_OFFSET * scale;
            draw_text(kind.label(), NSPoint::new(c.x + label_r * dir_x, c.y + label_r * dir_y), 10.0);
        }

        if let Some((radius, alpha)) = pulse(elapsed) {
            let ring = NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
                NSPoint::new(c.x - radius, c.y - radius),
                NSSize::new(radius * 2.0, radius * 2.0),
            ));
            NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, alpha).setStroke();
            ring.setLineWidth(3.0);
            ring.stroke();
        }

        // Centre: what is dragged, and where it goes when the cursor is on a slice.
        let title = iv.title.borrow();
        match hovered {
            Some(i) => {
                draw_text(&format!("{} to", short(&title, 10)), NSPoint::new(c.x, c.y + 13.0), 11.0);
                draw_text(targets[i].label(), NSPoint::new(c.x, c.y - 6.0), 18.0);
            }
            None => draw_text(&short(&title, 12), c, 13.0),
        }
    }
}

/// Fixed per-kind colour: fully opaque so it reads on the dark disc, brighter under the cursor.
fn color(kind: Kind, hot: bool) -> Retained<NSColor> {
    NSColor::colorWithHue_saturation_brightness_alpha(kind.hue() as f64 / 360.0, 0.62, if hot { 0.98 } else { 0.8 }, 1.0)
}

/// Bold white text centred on `center`, with a soft dark copy underneath so it reads on any slice colour.
fn draw_text(text: &str, center: NSPoint, size: f64) {
    let s = NSString::from_str(text);
    let font = NSFont::boldSystemFontOfSize(size);
    let draw = |color: &NSColor, dx: f64, dy: f64| {
        let attrs: Retained<NSDictionary<NSString, AnyObject>> = unsafe {
            NSDictionary::from_slices(
                &[NSFontAttributeName, NSForegroundColorAttributeName],
                &[font.as_ref() as &AnyObject, color.as_ref() as &AnyObject],
            )
        };
        unsafe {
            let size: NSSize = s.sizeWithAttributes(Some(&attrs));
            s.drawAtPoint_withAttributes(
                NSPoint::new(center.x - size.width / 2.0 + dx, center.y - size.height / 2.0 + dy),
                Some(&attrs),
            );
        }
    };
    draw(&NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.45), 1.0, -1.0);
    draw(&NSColor::whiteColor(), 0.0, 0.0);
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
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(HALF * 2.0, HALF * 2.0));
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
    /// `title` is what the centre shows: the dragged file's name, or the file count.
    pub fn show(&self, center: (f64, f64), targets: &[Kind], title: &str) {
        let iv = self.view.ivars();
        self.center.set(center);
        *iv.targets.borrow_mut() = targets.to_vec();
        *iv.title.borrow_mut() = title.to_string();
        iv.hovered.set(None);
        iv.shown_at.set(Some(Instant::now()));
        self.panel.setAlphaValue(pop(0.0).1);
        self.panel.setFrameOrigin(NSPoint::new(center.0 - HALF, center.1 - HALF));
        self.view.setNeedsDisplay(true);
        self.panel.orderFrontRegardless(); // never makes Cyclone active, Finder keeps focus

        // Redraw 60 times a second for the pop-in and the pulse, then stop the timer.
        let view = self.view.clone();
        let tick = RcBlock::new(move |timer: NonNull<NSTimer>| {
            let elapsed = view.ivars().elapsed();
            if let Some(window) = view.window() {
                window.setAlphaValue(pop(elapsed).1);
            }
            view.setNeedsDisplay(true);
            if elapsed >= PULSE_SECS {
                unsafe { timer.as_ref().invalidate() };
            }
        });
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0 / 60.0, true, &tick) };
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

    /// Offscreen render for the examples: draws the wheel fully popped in (no timer, panel never
    /// ordered front) and returns it as PNG bytes.
    #[allow(dead_code)]
    pub fn snapshot_png(&self, targets: &[Kind], title: &str, hovered: Option<usize>) -> Option<Vec<u8>> {
        let iv = self.view.ivars();
        *iv.targets.borrow_mut() = targets.to_vec();
        *iv.title.borrow_mut() = title.to_string();
        iv.hovered.set(hovered);
        iv.shown_at.set(None); // no pop-in, no pulse
        let bounds = self.view.bounds();
        let rep = self.view.bitmapImageRepForCachingDisplayInRect(bounds)?;
        self.view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
        let props = NSDictionary::new();
        let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &props) }?;
        Some(data.to_vec())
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
    fn pop_in_grows_from_80_percent_and_fades_in() {
        assert_eq!(pop(0.0), (0.8, 0.3));
        assert_eq!(pop(POP_SECS), (1.0, 1.0));
        assert_eq!(pop(5.0), (1.0, 1.0));
        let (scale, alpha) = pop(POP_SECS / 2.0);
        assert!(scale > 0.8 && scale < 1.0 && alpha > 0.0 && alpha < 1.0);
    }

    #[test]
    fn pulse_ring_expands_fades_and_ends() {
        let (r0, a0) = pulse(0.0).unwrap();
        let (r1, a1) = pulse(PULSE_SECS * 0.9).unwrap();
        assert!(r1 > r0 && a1 < a0);
        assert!(r1 < HALF, "ring must stay inside the panel");
        assert_eq!(pulse(PULSE_SECS), None);
        assert_eq!(pulse(f64::MAX), None);
    }

    #[test]
    fn centre_title_is_the_name_or_the_count() {
        assert_eq!(title_for(&[PathBuf::from("/a/report.pdf")]), "report.pdf");
        assert_eq!(title_for(&[PathBuf::from("a"), PathBuf::from("b"), PathBuf::from("c")]), "3 files");
        assert_eq!(short("short.pdf", 12), "short.pdf");
        assert_eq!(short("a-very-long-file-name.pdf", 12), "a-very-long…");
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
