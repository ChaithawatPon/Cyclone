//! The Wheel: a borderless, non-activating panel that draws one slice per target format.
//! It only displays. The caller passes the cursor point to `hover`.

use std::cell::{Cell, RefCell};
use std::f64::consts::{PI, TAU};
use std::path::PathBuf;
use std::ptr::NonNull;
use std::time::Instant;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSBitmapImageFileType, NSColor, NSFont, NSFontAttributeName,
    NSForegroundColorAttributeName, NSPanel, NSScreen, NSStringDrawing, NSView,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString, NSTimer};

use crate::formats::{self, Kind};
use crate::icons::{self, Page};

/// Inside this radius the cursor picks no slice (dead zone).
pub const INNER: f64 = 52.0;
/// Outside this radius the cursor picks no slice.
pub const OUTER: f64 = 160.0;
/// Page-size ring: chip centres sit this far from the wheel centre, chips have this radius.
const RING_RADIUS: f64 = OUTER + 40.0;
const CHIP_R: f64 = 30.0;
/// Degrees between two chips on the ring, and the angular margin around the ring for the hover zone.
const RING_STEP: f64 = 26.0;
const RING_ARC: f64 = 12.0;
/// Outermost reach of the ring, from the wheel centre.
const RING_EDGE: f64 = RING_RADIUS + CHIP_R;
/// Room around the ring for the dark disc and the grown slice.
const MARGIN: f64 = 12.0;
/// Half the panel size; the wheel is drawn around (HALF, HALF). Big enough for the ring.
const HALF: f64 = RING_EDGE + MARGIN;
/// The pop-in (scale and fade) lasts this long, in seconds.
const POP_SECS: f64 = 0.12;
/// The pulse ring lasts this long, in seconds.
const PULSE_SECS: f64 = 0.35;
/// Icon and name stack: this much air between them, and the stack's centre sits on the middle of the band.
const MARK_GAP: f64 = 3.0;
const MID_RADIUS: f64 = (INNER + (OUTER - 8.0)) / 2.0;
/// Icon size of a page-size chip, in points.
const CHIP_ICON: f64 = 34.0;
/// White separator between slices, in points.
const SEPARATOR: f64 = 4.0;
/// Fill of a slice with no tint (never reached: every slice label has one).
const GREY: (f64, f64, f64) = (0.9, 0.9, 0.9);
/// Slice name size: small enough to clear the white centre circle.
const SLICE_TEXT: f64 = 9.0;
/// Popup-menu window level, above normal and floating windows.
const POPUP_LEVEL: isize = 101;
/// The four page-size choices, in ring order.
pub const PAGES: [Page; 4] = [Page::Original, Page::A4, Page::A5, Page::A6];
/// Screen rectangle the ring must stay on: (min x, min y, max x, max y).
pub type Bounds = (f64, f64, f64, f64);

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

/// What is dragged: how many files, and whether they are all pictures. Decides the slice label and the ring.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drag {
    pub count: usize,
    pub images: bool,
}

impl Drag {
    pub fn of(files: &[PathBuf]) -> Drag {
        Drag { count: files.len(), images: !files.is_empty() && files.iter().all(|f| formats::is_merge_image(f)) }
    }
}

/// What a slice reads. The image PDF slice says SINGLE PDF for several pictures: one page per picture file.
pub fn slice_label(kind: Kind, drag: Drag) -> &'static str {
    if kind == Kind::Pdf && drag.images && drag.count >= 2 { "SINGLE PDF" } else { kind.label() }
}

/// Where a slice's icon and name sit, relative to the wheel centre, and how much the name is shrunk to fit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marks {
    pub icon: (f64, f64),
    pub icon_size: f64,
    pub label: (f64, f64),
    pub label_scale: f64,
}

/// Estimated box of a slice label at full size (width, height), in points. Bold capitals are about 0.6 em wide,
/// so 0.7 em per character leaves a margin.
pub fn label_box(text: &str) -> (f64, f64) {
    (text.chars().count() as f64 * SLICE_TEXT * 0.7, SLICE_TEXT * 1.3)
}

/// Icon above name, the pair centred on the middle of the band along slice `index`'s direction. The icon is 60 pt
/// for up to 6 slices, 50 pt for more. The name shrinks (`label_scale`, down to half) until the pair lies inside the
/// band (clear of the centre circle and the ring edge) and inside the slice's own wedge.
pub fn slice_marks(slices: usize, index: usize, label: (f64, f64)) -> Marks {
    let icon_size = if slices <= 6 { 60.0 } else { 50.0 };
    let a = (90.0 - index as f64 * 360.0 / slices as f64).to_radians();
    let centre = (MID_RADIUS * a.cos(), MID_RADIUS * a.sin());
    // Half a wedge, less a degree of air. A single slice is the whole disc.
    let half_wedge = if slices > 1 { PI / slices as f64 - 1f64.to_radians() } else { PI };
    let (lo, hi) = (INNER + MARK_GAP, OUTER - 8.0 - MARK_GAP);
    let fits = |scale: f64| {
        let h = icon_size + MARK_GAP + label.1 * scale;
        let hw = icon_size.max(label.0 * scale) / 2.0;
        [(-hw, -h / 2.0), (hw, -h / 2.0), (hw, h / 2.0), (-hw, h / 2.0)].iter().all(|&(dx, dy)| {
            let (x, y) = (centre.0 + dx, centre.1 + dy);
            let off = (y.atan2(x) - a + PI).rem_euclid(TAU) - PI;
            (lo..=hi).contains(&x.hypot(y)) && off.abs() <= half_wedge
        })
    };
    let label_scale = (0..=10).map(|k| 1.0 - 0.05 * k as f64).find(|&s| fits(s)).unwrap_or(0.5);
    Marks {
        icon: (centre.0, centre.1 + (MARK_GAP + label.1 * label_scale) / 2.0),
        icon_size,
        label: (centre.0, centre.1 - (icon_size + MARK_GAP) / 2.0),
        label_scale,
    }
}

/// The slice colour under the cursor: the pastel made darker and more saturated (the hovered slice stands out).
/// The lowest channel drops to 85%, and the colour spread grows by up to 1.6 times, never past full brightness.
pub fn hot_tint(rgb: (f64, f64, f64)) -> (f64, f64, f64) {
    let low = rgb.0.min(rgb.1).min(rgb.2);
    let top = rgb.0.max(rgb.1).max(rgb.2);
    let base = low * 0.85;
    let k = if top > low { 1.6f64.min((1.0 - base) / (top - low)) } else { 1.6 };
    let f = |c: f64| base + (c - low) * k;
    (f(rgb.0), f(rgb.1), f(rgb.2))
}

/// Text under a page-size chip.
pub fn page_label(page: Page) -> &'static str {
    match page {
        Page::Original => "ORIGINAL",
        Page::A4 => "A4",
        Page::A5 => "A5",
        Page::A6 => "A6",
    }
}

/// A slice that opens the page-size ring: MERGE PDF, and the PDF slice of a picture drag. Never a document.
pub fn page_capable(kind: Kind, drag: Drag) -> bool {
    kind == Kind::MergePdf || (kind == Kind::Pdf && drag.images)
}

/// Chip positions of the ring beside the slice centred at `mid` (clockwise degrees from top).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    mid: f64,
    angles: [f64; 4],
}

/// Angle `deg` relative to `mid`, in -180..180.
fn rel_angle(deg: f64, mid: f64) -> f64 {
    let d = (deg - mid).rem_euclid(360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

/// Point at `r` from `c` on the clockwise angle `deg` from top (y-up).
fn polar(c: (f64, f64), r: f64, deg: f64) -> (f64, f64) {
    let a = deg.to_radians();
    (c.0 + r * a.sin(), c.1 + r * a.cos())
}

/// Ring for the slice centred at `mid`. With `bounds`, the arc turns by the smallest shift (up to 45 degrees)
/// that keeps the most chips fully on screen; without bounds it is not turned.
pub fn ring_layout(center: (f64, f64), mid: f64, bounds: Option<Bounds>) -> Ring {
    let at = |shift: f64| {
        let mut angles = [0.0; 4];
        for (k, a) in angles.iter_mut().enumerate() {
            *a = mid + shift + (k as f64 - 1.5) * RING_STEP;
        }
        Ring { mid, angles }
    };
    let Some(b) = bounds else { return at(0.0) };
    let inside = |ring: &Ring| {
        ring.angles
            .iter()
            .filter(|&&a| {
                let (x, y) = polar(center, RING_RADIUS, a);
                x - CHIP_R >= b.0 && y - CHIP_R >= b.1 && x + CHIP_R <= b.2 && y + CHIP_R <= b.3
            })
            .count()
    };
    let mut best = at(0.0);
    let mut best_n = inside(&best);
    for step in 1..=15 {
        for shift in [3.0 * step as f64, -3.0 * step as f64] {
            let cand = at(shift);
            let n = inside(&cand);
            if n > best_n {
                best = cand;
                best_n = n;
            }
        }
    }
    best
}

/// The chip under `point`, if any.
pub fn ring_pick(center: (f64, f64), ring: &Ring, point: (f64, f64)) -> Option<Page> {
    (0..4).find_map(|k| {
        let (x, y) = polar(center, RING_RADIUS, ring.angles[k]);
        ((point.0 - x).hypot(point.1 - y) <= CHIP_R + 4.0).then_some(PAGES[k])
    })
}

/// True in the band beside the slice that the open ring fills, between the wheel edge and the chips.
/// The cursor crosses it on the way from the slice to a chip, so the ring stays open there.
pub fn ring_zone(center: (f64, f64), ring: &Ring, point: (f64, f64)) -> bool {
    let (dx, dy) = (point.0 - center.0, point.1 - center.1);
    if !(OUTER..=RING_EDGE + 4.0).contains(&dx.hypot(dy)) {
        return false;
    }
    let rel = rel_angle(dx.atan2(dy).to_degrees(), ring.mid);
    let (lo, hi) = ring
        .angles
        .iter()
        .fold((0.0_f64, 0.0_f64), |(lo, hi), &a| {
            let r = rel_angle(a, ring.mid);
            (lo.min(r), hi.max(r))
        });
    rel >= lo - RING_ARC && rel <= hi + RING_ARC
}

/// The ring to show after the cursor moved: an open ring stays while the cursor is on its slice or on the ring;
/// otherwise a page-capable slice under the cursor opens one, and nothing else does. Returns the slice index.
pub fn next_ring(open: Option<usize>, slice: Option<usize>, on_ring: bool, page_ok: impl Fn(usize) -> bool) -> Option<usize> {
    match open {
        Some(s) if slice == Some(s) || on_ring => Some(s),
        _ => slice.filter(|&i| page_ok(i)),
    }
}

/// What the cursor is over when the wheel is dropped: a slice, and the page size when a chip was under it.
/// `Original` is the default, so a drop on the slice itself keeps the picture size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pick {
    pub kind: Kind,
    pub page: Page,
}

/// What a drop does. The caller runs it; this only decides.
#[derive(Debug, PartialEq)]
pub enum Action {
    AirDrop,
    /// All dragged pictures into one PDF, at this page size.
    Merge(Page),
    /// One PDF per dragged picture, one page each, at this page size.
    SinglePdfs(Page),
    /// The usual conversion of each file to this kind.
    Convert(Kind),
}

pub fn drop_action(pick: Pick, drag: Drag) -> Action {
    match pick.kind {
        Kind::AirDrop => Action::AirDrop,
        Kind::MergePdf => Action::Merge(pick.page),
        Kind::Pdf if drag.images && pick.page != Page::Original => Action::SinglePdfs(pick.page),
        kind => Action::Convert(kind),
    }
}

/// The hover decision: the open ring, the chip and the slice under the cursor, and what a drop there would pick.
pub struct Hover {
    pub ring: Option<(usize, Ring)>,
    pub chip: Option<Page>,
    pub hovered: Option<usize>,
    pub pick: Option<Pick>,
}

/// Where the cursor is, given the ring that was open before. Pure, so the Wheel and the tests run the same code.
pub fn hover_step(
    prev: Option<(usize, Ring)>,
    center: (f64, f64),
    targets: &[Kind],
    drag: Drag,
    bounds: Option<Bounds>,
    point: (f64, f64),
) -> Hover {
    let n = targets.len();
    let slice = slice_at(center, point, n);
    let on_ring = prev.is_some_and(|(_, r)| ring_pick(center, &r, point).is_some() || ring_zone(center, &r, point));
    let slot = next_ring(prev.map(|p| p.0), slice, on_ring, |i| page_capable(targets[i], drag));
    let ring = slot.map(|s| match prev {
        Some((p, r)) if p == s => (s, r),
        _ => (s, ring_layout(center, s as f64 * 360.0 / n as f64, bounds)),
    });
    let chip = ring.and_then(|(_, r)| ring_pick(center, &r, point));
    let hovered = ring.map(|(s, _)| s).or(slice);
    let pick = hovered.map(|i| Pick { kind: targets[i], page: chip.unwrap_or(Page::Original) });
    Hover { ring, chip, hovered, pick }
}

/// What the drop logic needs from the screen. The Wheel implements it; tests use a fake with the same hover decision.
pub trait Screen {
    fn show(&self, center: (f64, f64), targets: &[Kind], title: &str, drag: Drag);
    fn hover(&self, point: (f64, f64)) -> Option<Pick>;
    fn hide(&self);
}

/// `(scale, alpha)` of the pop-in `elapsed` seconds after the wheel opened.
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

/// Visible area of the screen that holds `center`, if any.
fn screen_bounds(center: (f64, f64)) -> Option<Bounds> {
    let mtm = MainThreadMarker::new()?;
    NSScreen::screens(mtm).iter().map(|s| s.visibleFrame()).find_map(|f| {
        let (x0, y0) = (f.origin.x, f.origin.y);
        let (x1, y1) = (x0 + f.size.width, y0 + f.size.height);
        let inside = center.0 >= x0 && center.0 <= x1 && center.1 >= y0 && center.1 <= y1;
        inside.then_some((x0, y0, x1, y1))
    })
}

#[derive(Default)]
struct Ivars {
    targets: RefCell<Vec<Kind>>,
    drag: Cell<Drag>,
    hovered: Cell<Option<usize>>,
    /// The open page-size ring: the slice it belongs to, and its chips.
    ring: RefCell<Option<(usize, Ring)>>,
    chip: Cell<Option<Page>>,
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
        let drag = iv.drag.get();

        // White disc with a subtle grey edge.
        disc(c, (OUTER + 8.0) * scale, &NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.97), 1.0);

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
            let label = slice_label(*kind, drag);
            let base = icons::tint(label).unwrap_or(GREY);
            let (r, g, b) = if hot { hot_tint(base) } else { base };
            NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0).setFill();
            path.fill();
            NSColor::whiteColor().setStroke();
            path.setLineWidth(SEPARATOR);
            path.stroke();

            let marks = slice_marks(n, i, label_box(label));
            let icon_at = NSPoint::new(c.x + marks.icon.0 * scale, c.y + marks.icon.1 * scale);
            let label_at = NSPoint::new(c.x + marks.label.0 * scale, c.y + marks.label.1 * scale);
            icons::draw(label, icon_at, marks.icon_size * scale);
            draw_text(label, label_at, SLICE_TEXT * marks.label_scale, true);
        }

        // Centre circle: the dead zone, white with the name or target inside.
        disc(c, INNER * scale, &NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 1.0), 1.0);

        // Page-size ring beside the open slice: white chips, coloured page icons, dark labels.
        if let Some((_, ring)) = *iv.ring.borrow() {
            for (k, page) in PAGES.iter().enumerate() {
                let hot = iv.chip.get() == Some(*page);
                let p = polar((c.x, c.y), RING_RADIUS * scale, ring.angles[k]);
                let p = NSPoint::new(p.0, p.1);
                let edge = if hot { 3.0 } else { 1.2 };
                disc(p, CHIP_R * scale, &NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 1.0), edge);
                icons::draw(page_label(*page), NSPoint::new(p.x, p.y + 8.0 * scale), CHIP_ICON * scale);
                draw_text(page_label(*page), NSPoint::new(p.x, p.y - 17.0 * scale), 8.0, true);
            }
        }

        if let Some((radius, alpha)) = pulse(elapsed) {
            let ring = NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
                NSPoint::new(c.x - radius, c.y - radius),
                NSSize::new(radius * 2.0, radius * 2.0),
            ));
            NSColor::colorWithSRGBRed_green_blue_alpha(0.25, 0.25, 0.3, alpha).setStroke();
            ring.setLineWidth(3.0);
            ring.stroke();
        }

        // Centre: what is dragged, and where it goes when the cursor is on a slice.
        let title = iv.title.borrow();
        match hovered {
            Some(i) => {
                draw_text(&format!("{} to", short(&title, 10)), NSPoint::new(c.x, c.y + 13.0), 11.0, true);
                let name = slice_label(targets[i], drag);
                let size = if name.len() > 6 { 15.0 } else { 18.0 };
                draw_text(name, NSPoint::new(c.x, c.y - 6.0), size, true);
            }
            None => draw_text(&short(&title, 12), c, 13.0, true),
        }
    }
}

/// A filled circle at `c` with a grey edge of `edge` points.
fn disc(c: NSPoint, r: f64, fill: &NSColor, edge: f64) {
    let path = NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
        NSPoint::new(c.x - r, c.y - r),
        NSSize::new(r * 2.0, r * 2.0),
    ));
    fill.setFill();
    path.fill();
    NSColor::colorWithSRGBRed_green_blue_alpha(0.72, 0.73, 0.77, 1.0).setStroke();
    path.setLineWidth(edge);
    path.stroke();
}

/// Bold text centred on `center`. Dark text for the white parts (centre, ring, pale slice); otherwise white
/// with a soft dark copy underneath so it reads on any slice colour.
fn draw_text(text: &str, center: NSPoint, size: f64, dark: bool) {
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
    if dark {
        draw(&NSColor::colorWithSRGBRed_green_blue_alpha(0.12, 0.12, 0.14, 1.0), 0.0, 0.0);
    } else {
        draw(&NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.45), 1.0, -1.0);
        draw(&NSColor::whiteColor(), 0.0, 0.0);
    }
}

/// Borderless non-activating floating panel holding the wheel view.
pub struct Wheel {
    panel: Retained<NSPanel>,
    view: Retained<WheelView>,
    center: Cell<(f64, f64)>,
    bounds: Cell<Option<Bounds>>,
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
        Wheel { panel, view, center: Cell::new((0.0, 0.0)), bounds: Cell::new(None) }
    }

    /// Show the wheel centred on `center` (screen coords, y-up), slices in the order given.
    /// `title` is what the centre shows: the dragged file's name, or the file count.
    pub fn show(&self, center: (f64, f64), targets: &[Kind], title: &str, drag: Drag) {
        let iv = self.view.ivars();
        self.center.set(center);
        self.bounds.set(screen_bounds(center));
        *iv.targets.borrow_mut() = targets.to_vec();
        *iv.title.borrow_mut() = title.to_string();
        iv.drag.set(drag);
        iv.hovered.set(None);
        *iv.ring.borrow_mut() = None;
        iv.chip.set(None);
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

    /// Highlight and return what is under `point` (screen coords): the slice, or a page-size chip of the open ring.
    pub fn hover(&self, point: (f64, f64)) -> Option<Pick> {
        let iv = self.view.ivars();
        let targets = iv.targets.borrow();
        let h = hover_step(*iv.ring.borrow(), self.center.get(), &targets, iv.drag.get(), self.bounds.get(), point);
        *iv.ring.borrow_mut() = h.ring;
        iv.chip.set(h.chip);
        iv.hovered.set(h.hovered);
        self.view.setNeedsDisplay(true);
        h.pick
    }

    /// Hide the wheel.
    pub fn hide(&self) {
        self.panel.orderOut(None);
    }

    /// Offscreen render for the examples: draws the wheel fully popped in (no timer, panel never
    /// ordered front) and returns it as PNG bytes. A `hovered` page-capable slice opens its ring.
    #[allow(dead_code)]
    pub fn snapshot_png(&self, targets: &[Kind], title: &str, hovered: Option<usize>, drag: Drag) -> Option<Vec<u8>> {
        let iv = self.view.ivars();
        *iv.targets.borrow_mut() = targets.to_vec();
        *iv.title.borrow_mut() = title.to_string();
        iv.drag.set(drag);
        iv.hovered.set(hovered);
        let ring = hovered
            .filter(|&i| page_capable(targets[i], drag))
            .map(|i| (i, ring_layout((HALF, HALF), i as f64 * 360.0 / targets.len() as f64, None)));
        *iv.ring.borrow_mut() = ring;
        iv.chip.set(None);
        iv.shown_at.set(None); // no pop-in, no pulse
        let bounds = self.view.bounds();
        let rep = self.view.bitmapImageRepForCachingDisplayInRect(bounds)?;
        self.view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
        let props = NSDictionary::new();
        let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &props) }?;
        Some(data.to_vec())
    }
}

impl Screen for Wheel {
    fn show(&self, center: (f64, f64), targets: &[Kind], title: &str, drag: Drag) {
        Wheel::show(self, center, targets, title, drag);
    }

    fn hover(&self, point: (f64, f64)) -> Option<Pick> {
        Wheel::hover(self, point)
    }

    fn hide(&self) {
        Wheel::hide(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: (f64, f64) = (500.0, 500.0);
    fn at(deg_cw_from_top: f64, r: f64) -> (f64, f64) {
        polar(C, r, deg_cw_from_top)
    }
    fn png_drag(n: usize) -> Drag {
        Drag { count: n, images: true }
    }
    const DOCS: Drag = Drag { count: 2, images: false };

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
    fn panel_holds_the_whole_ring() {
        // Chips do not overlap each other.
        let gap = 2.0 * RING_RADIUS * (RING_STEP / 2.0).to_radians().sin() - 2.0 * CHIP_R;
        assert!(gap > 8.0, "chips too close: {gap}");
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

    #[test]
    fn image_pdf_slice_says_single_pdf_for_two_or_more() {
        assert_eq!(slice_label(Kind::Pdf, png_drag(2)), "SINGLE PDF");
        assert_eq!(slice_label(Kind::Pdf, png_drag(1)), "PDF");
        // A document drag keeps the plain label, even with several files.
        assert_eq!(slice_label(Kind::Pdf, DOCS), "PDF");
        assert_eq!(slice_label(Kind::Png, png_drag(3)), "PNG");
        assert_eq!(slice_label(Kind::MergePdf, png_drag(2)), "MERGE PDF");
    }

    #[test]
    fn drag_counts_files_and_knows_pictures() {
        let p = |n: &str| PathBuf::from(n);
        assert_eq!(Drag::of(&[p("a.png"), p("b.JPG")]), Drag { count: 2, images: true });
        assert_eq!(Drag::of(&[p("a.png"), p("b.csv")]), Drag { count: 2, images: false });
        assert_eq!(Drag::of(&[]), Drag::default());
    }

    #[test]
    fn only_merge_and_picture_pdf_open_the_ring() {
        assert!(page_capable(Kind::MergePdf, png_drag(2)));
        assert!(page_capable(Kind::Pdf, png_drag(1)));
        assert!(!page_capable(Kind::Pdf, DOCS), "a document never gets page sizes");
        assert!(!page_capable(Kind::Docx, DOCS));
        assert!(!page_capable(Kind::Jpeg, png_drag(1)));
    }

    #[test]
    fn ring_chips_sit_on_an_arc_around_their_slice() {
        let ring = ring_layout(C, 0.0, None);
        assert_eq!(ring.angles, [-39.0, -13.0, 13.0, 39.0]);
        let ring = ring_layout(C, 90.0, None);
        assert_eq!(ring.angles, [51.0, 77.0, 103.0, 129.0]);
    }

    #[test]
    fn a_chip_centre_picks_its_size_and_the_slice_picks_none() {
        let ring = ring_layout(C, 0.0, None);
        for (k, page) in PAGES.iter().enumerate() {
            let (x, y) = polar(C, RING_RADIUS, ring.angles[k]);
            assert_eq!(ring_pick(C, &ring, (x, y)), Some(*page));
        }
        assert_eq!(ring_pick(C, &ring, at(0.0, OUTER - 10.0)), None, "the slice is not a chip");
        assert_eq!(ring_pick(C, &ring, at(180.0, RING_RADIUS)), None, "far side has no chip");
    }

    #[test]
    fn ring_zone_is_the_band_beside_the_slice_only() {
        let ring = ring_layout(C, 0.0, None);
        assert!(ring_zone(C, &ring, at(0.0, OUTER + 10.0)), "just past the slice edge");
        assert!(ring_zone(C, &ring, at(30.0, RING_RADIUS)), "between the chips");
        assert!(!ring_zone(C, &ring, at(0.0, OUTER - 10.0)), "inside the wheel");
        assert!(!ring_zone(C, &ring, at(0.0, RING_EDGE + 30.0)), "beyond the ring");
        assert!(!ring_zone(C, &ring, at(180.0, OUTER + 10.0)), "other side of the wheel");
    }

    #[test]
    fn ring_turns_to_stay_on_screen_and_keeps_the_most_chips() {
        // Slice at 3 o'clock, wheel near the right edge: the unturned arc runs off screen.
        let bounds = Some((0.0, 0.0, 600.0, 1000.0));
        let inside = |r: Ring| r.angles.iter().filter(|&&a| {
            let (x, y) = polar(C, RING_RADIUS, a);
            x - CHIP_R >= 0.0 && x + CHIP_R <= 600.0 && y - CHIP_R >= 0.0 && y + CHIP_R <= 1000.0
        }).count();
        let plain = ring_layout(C, 90.0, None);
        let turned = ring_layout(C, 90.0, bounds);
        assert!(inside(turned) > inside(plain), "turning must bring chips on screen");
        assert!(inside(turned) > 0);
        // Room for everything: no turn.
        assert_eq!(ring_layout(C, 0.0, Some((0.0, 0.0, 1000.0, 1000.0))), ring_layout(C, 0.0, None));
    }

    #[test]
    fn open_ring_stays_on_slice_or_ring_and_closes_otherwise() {
        let capable = |i: usize| i != 1;
        // Nothing open, a capable slice under the cursor opens its ring.
        assert_eq!(next_ring(None, Some(0), false, capable), Some(0));
        // A non-capable slice opens nothing.
        assert_eq!(next_ring(None, Some(1), false, capable), None);
        // Open ring: kept while the cursor is on its slice or on the ring.
        assert_eq!(next_ring(Some(0), Some(0), false, capable), Some(0));
        assert_eq!(next_ring(Some(0), None, true, capable), Some(0));
        // Off both: closed.
        assert_eq!(next_ring(Some(0), None, false, capable), None);
        // Moved onto another slice: that one decides.
        assert_eq!(next_ring(Some(0), Some(2), false, capable), Some(2));
        assert_eq!(next_ring(Some(0), Some(1), false, capable), None);
    }

    #[test]
    fn drop_on_merge_or_picture_pdf_uses_the_chosen_size() {
        let merge = Pick { kind: Kind::MergePdf, page: Page::A5 };
        assert_eq!(drop_action(merge, png_drag(2)), Action::Merge(Page::A5));
        let single = Pick { kind: Kind::Pdf, page: Page::A4 };
        assert_eq!(drop_action(single, png_drag(3)), Action::SinglePdfs(Page::A4));
        // The slice itself (Original) keeps the existing convert path.
        let original = Pick { kind: Kind::Pdf, page: Page::Original };
        assert_eq!(drop_action(original, png_drag(3)), Action::Convert(Kind::Pdf));
        assert_eq!(drop_action(Pick { kind: Kind::MergePdf, page: Page::Original }, png_drag(2)), Action::Merge(Page::Original));
        assert_eq!(drop_action(Pick { kind: Kind::AirDrop, page: Page::Original }, png_drag(2)), Action::AirDrop);
        assert_eq!(drop_action(Pick { kind: Kind::Docx, page: Page::Original }, DOCS), Action::Convert(Kind::Docx));
    }

    #[test]
    fn page_chips_have_their_labels() {
        let labels: Vec<&str> = PAGES.iter().map(|p| page_label(*p)).collect();
        assert_eq!(labels, ["ORIGINAL", "A4", "A5", "A6"]);
    }

    fn rect_of(center: (f64, f64), size: (f64, f64)) -> (f64, f64, f64, f64) {
        (center.0 - size.0 / 2.0, center.1 - size.1 / 2.0, center.0 + size.0 / 2.0, center.1 + size.1 / 2.0)
    }

    fn overlaps(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
        a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
    }

    #[test]
    fn icon_and_name_stay_apart_and_inside_their_slice() {
        // Real slice names, plus a long one that forces the name to shrink.
        let mut texts: Vec<String> = ["PNG", "JPEG", "PDF", "SINGLE PDF", "CUTOUT", "MERGE PDF", "AIRDROP", "DOCX", "MOV"]
            .map(String::from)
            .to_vec();
        texts.push("W".repeat(12));
        for n in 1..=8 {
            for i in 0..n {
                for text in &texts {
                    let (lw, lh) = label_box(text);
                    let m = slice_marks(n, i, (lw, lh));
                    let label = rect_of(m.label, (lw * m.label_scale, lh * m.label_scale));
                    let icon = rect_of(m.icon, (m.icon_size, m.icon_size));
                    assert!(!overlaps(label, icon), "{n} slices, slice {i}, {text:?}: label {label:?} icon {icon:?}");
                    let a = (90.0 - i as f64 * 360.0 / n as f64).to_radians();
                    for r in [label, icon] {
                        for (x, y) in [(r.0, r.1), (r.2, r.1), (r.2, r.3), (r.0, r.3)] {
                            let d = x.hypot(y);
                            assert!(d >= INNER && d <= OUTER - 8.0, "{n}/{i} {text:?}: corner at {d} leaves the band");
                            if n > 1 {
                                let off = (y.atan2(x) - a + PI).rem_euclid(TAU) - PI;
                                assert!(off.abs() <= PI / n as f64, "{n}/{i} {text:?}: corner leaves the slice");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn hovered_slice_is_darker_and_stronger_than_its_pastel() {
        for name in ["PNG", "TXT", "MERGE PDF", "AIRDROP"] {
            let base = icons::tint(name).unwrap();
            let hot = hot_tint(base);
            let sum = |c: (f64, f64, f64)| c.0 + c.1 + c.2;
            let chroma = |c: (f64, f64, f64)| c.0.max(c.1).max(c.2) - c.0.min(c.1).min(c.2);
            assert!(sum(hot) < sum(base), "{name} not darker");
            assert!(chroma(hot) > chroma(base), "{name} not more saturated");
        }
    }
}
