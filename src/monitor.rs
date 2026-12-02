//! Shift-drag monitor: watches mouse and Shift events during a Finder file drag.
//! `Machine` is the pure state machine (unit tested); `start` feeds it from AppKit.

use std::path::PathBuf;

/// What the monitor reports to the wheel.
#[derive(Debug, PartialEq)]
pub enum DragEvent {
    /// Shift pressed during a Finder file drag.
    Start { point: (f64, f64), files: Vec<PathBuf> },
    /// Cursor moved while the wheel is active.
    Move { point: (f64, f64) },
    /// Shift released or drag ended without a drop.
    Cancel,
    /// Mouse up while the wheel was active.
    Drop { point: (f64, f64), files: Vec<PathBuf> },
}

/// One raw input, already read from AppKit. `files` are the supported files on the drag pasteboard.
#[derive(Debug)]
pub enum Input {
    Down { point: (f64, f64) },
    Dragged { point: (f64, f64), shift: bool, files: Vec<PathBuf> },
    Flags { point: (f64, f64), shift: bool, button_down: bool, files: Vec<PathBuf> },
    Up { point: (f64, f64) },
}

/// Minimum cursor movement (points) before mouse-down motion counts as a drag.
const DRAG_THRESHOLD: f64 = 4.0;

/// Drag state: Shift during a Finder file drag opens the Wheel.
#[derive(Default)]
pub struct Machine {
    down_at: Option<(f64, f64)>,
    dragging: bool,
    active: bool,
    files: Vec<PathBuf>,
}

impl Machine {
    /// Feed one input; returns the event to report, if any.
    pub fn feed(&mut self, input: Input) -> Option<DragEvent> {
        match input {
            Input::Down { point } => {
                *self = Machine { down_at: Some(point), ..Machine::default() };
                None
            }
            Input::Dragged { point, shift, files } => {
                let start = *self.down_at.get_or_insert(point);
                if (point.0 - start.0).hypot(point.1 - start.1) >= DRAG_THRESHOLD {
                    self.dragging = true;
                }
                if !self.dragging {
                    return None;
                }
                self.remember(files);
                match (shift, self.active) {
                    (true, false) => self.activate(point),
                    (true, true) => Some(DragEvent::Move { point }),
                    (false, true) => self.cancel(),
                    (false, false) => None,
                }
            }
            Input::Flags { point, shift, button_down, files } => {
                if !button_down {
                    let ev = self.active.then_some(DragEvent::Cancel);
                    *self = Machine::default();
                    return ev;
                }
                if !self.dragging {
                    return None;
                }
                self.remember(files);
                match (shift, self.active) {
                    (true, false) => self.activate(point),
                    (false, true) => self.cancel(),
                    _ => None,
                }
            }
            Input::Up { point } => {
                let was = std::mem::take(self);
                was.active.then(|| DragEvent::Drop { point, files: was.files })
            }
        }
    }

    fn remember(&mut self, files: Vec<PathBuf>) {
        if !files.is_empty() {
            self.files = files;
        }
    }

    // Only file drags open the wheel; with no supported files there is nothing to convert.
    fn activate(&mut self, point: (f64, f64)) -> Option<DragEvent> {
        if self.files.is_empty() {
            return None;
        }
        self.active = true;
        Some(DragEvent::Start { point, files: self.files.clone() })
    }

    fn cancel(&mut self) -> Option<DragEvent> {
        self.active = false;
        Some(DragEvent::Cancel)
    }
}

/// Keeps the NSEvent monitors alive; dropping it removes them.
pub struct Monitor {
    tokens: Vec<objc2::rc::Retained<objc2::runtime::AnyObject>>,
}

impl Drop for Monitor {
    fn drop(&mut self) {
        for t in &self.tokens {
            unsafe { objc2_app_kit::NSEvent::removeMonitor(t) };
        }
    }
}

/// Start global and local monitors. Main thread only.
pub fn start(handler: impl Fn(DragEvent) + 'static) -> Monitor {
    use block2::RcBlock;
    use objc2_app_kit::{NSEvent, NSEventMask};
    use std::{cell::RefCell, ptr::NonNull, rc::Rc};

    let machine = RefCell::new(Machine::default());
    // changeCount of the drag pasteboard at mouse-down; it still holds the previous drag until a new one starts.
    let baseline = std::cell::Cell::new(0isize);
    let on_event = Rc::new(move |event: &NSEvent| {
        if let Some(input) = read_input(event, &baseline) {
            // Borrow ends before the handler runs, so the handler may re-enter safely.
            let out = machine.borrow_mut().feed(input);
            if let Some(ev) = out {
                handler(ev);
            }
        }
    });
    let mask = NSEventMask::LeftMouseDown
        | NSEventMask::LeftMouseDragged
        | NSEventMask::LeftMouseUp
        | NSEventMask::FlagsChanged;

    let f = on_event.clone();
    let global = RcBlock::new(move |e: NonNull<NSEvent>| f(unsafe { e.as_ref() }));
    let f = on_event;
    let local = RcBlock::new(move |e: NonNull<NSEvent>| -> *mut NSEvent {
        f(unsafe { e.as_ref() });
        e.as_ptr()
    });
    let tokens = unsafe {
        [
            NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &global),
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local),
        ]
    };
    Monitor { tokens: tokens.into_iter().flatten().collect() }
}

/// Turn an NSEvent into an `Input`, reading the cursor and the drag pasteboard.
fn read_input(event: &objc2_app_kit::NSEvent, baseline: &std::cell::Cell<isize>) -> Option<Input> {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
    let p = NSEvent::mouseLocation();
    let point = (p.x, p.y);
    let shift = event.modifierFlags().contains(NSEventModifierFlags::Shift);
    Some(match event.r#type() {
        NSEventType::LeftMouseDown => {
            baseline.set(drag_pasteboard().changeCount());
            Input::Down { point }
        }
        NSEventType::LeftMouseDragged => Input::Dragged { point, shift, files: drag_files(baseline.get()) },
        NSEventType::FlagsChanged => Input::Flags {
            point,
            shift,
            button_down: NSEvent::pressedMouseButtons() & 1 != 0,
            files: drag_files(baseline.get()),
        },
        NSEventType::LeftMouseUp => Input::Up { point },
        _ => return None,
    })
}

fn drag_pasteboard() -> objc2::rc::Retained<objc2_app_kit::NSPasteboard> {
    objc2_app_kit::NSPasteboard::pasteboardWithName(unsafe { objc2_app_kit::NSPasteboardNameDrag })
}

/// Supported files on the `drag` pasteboard, only if it changed since mouse-down (else it is a stale earlier drag).
fn drag_files(baseline: isize) -> Vec<PathBuf> {
    use crate::formats::Kind;
    use objc2_app_kit::NSPasteboardTypeFileURL;
    use objc2_foundation::NSURL;
    let pb = drag_pasteboard();
    if pb.changeCount() == baseline {
        return Vec::new();
    }
    let Some(items) = pb.pasteboardItems() else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| item.stringForType(unsafe { NSPasteboardTypeFileURL }))
        .filter_map(|s| NSURL::URLWithString(&s)?.path())
        .map(|p| PathBuf::from(p.to_string()))
        .filter(|p| Kind::from_path(p).is_some())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f() -> Vec<PathBuf> {
        vec![PathBuf::from("/a.png")]
    }
    fn drag(m: &mut Machine, x: f64, shift: bool) -> Option<DragEvent> {
        m.feed(Input::Dragged { point: (x, 0.0), shift, files: f() })
    }

    #[test]
    fn shift_drag_then_drop() {
        let mut m = Machine::default();
        m.feed(Input::Down { point: (0.0, 0.0) });
        assert_eq!(drag(&mut m, 2.0, true), None); // under 4 px threshold
        assert_eq!(drag(&mut m, 5.0, true), Some(DragEvent::Start { point: (5.0, 0.0), files: f() }));
        assert_eq!(drag(&mut m, 6.0, true), Some(DragEvent::Move { point: (6.0, 0.0) }));
        assert_eq!(m.feed(Input::Up { point: (7.0, 0.0) }), Some(DragEvent::Drop { point: (7.0, 0.0), files: f() }));
    }

    #[test]
    fn shift_pressed_mid_drag_and_released() {
        let mut m = Machine::default();
        m.feed(Input::Down { point: (0.0, 0.0) });
        assert_eq!(drag(&mut m, 10.0, false), None);
        let flags = |shift| Input::Flags { point: (10.0, 0.0), shift, button_down: true, files: vec![] };
        assert!(matches!(m.feed(flags(true)), Some(DragEvent::Start { .. })));
        assert_eq!(m.feed(flags(false)), Some(DragEvent::Cancel));
        assert_eq!(m.feed(Input::Up { point: (0.0, 0.0) }), None);
    }

    #[test]
    fn no_files_no_wheel() {
        let mut m = Machine::default();
        m.feed(Input::Down { point: (0.0, 0.0) });
        assert_eq!(m.feed(Input::Dragged { point: (9.0, 0.0), shift: true, files: vec![] }), None);
    }

    #[test]
    fn button_released_cancels() {
        let mut m = Machine::default();
        m.feed(Input::Down { point: (0.0, 0.0) });
        drag(&mut m, 9.0, true);
        let ev = m.feed(Input::Flags { point: (9.0, 0.0), shift: true, button_down: false, files: vec![] });
        assert_eq!(ev, Some(DragEvent::Cancel));
    }
}
