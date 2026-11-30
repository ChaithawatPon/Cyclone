mod convert;
mod formats;

fn main() {
    // UI wiring comes next (issue: wheel + Shift-drag monitor).
    let _ = (convert::convert, formats::Kind::Pdf);
}
