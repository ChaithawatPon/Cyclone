//! Background removal with the Vision framework that ships with macOS (the engine behind Finder's
//! "Remove Background"). Called with plain Objective-C messages, so there is no extra crate.
//! Needs macOS 14: older systems lack the request class, and then the slice is hidden.

use std::path::Path;

use objc2::encode::{Encoding, RefEncode};
use objc2::msg_send;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::{NSError, NSString, NSURL};

#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {}
#[link(name = "CoreImage", kind = "framework")]
unsafe extern "C" {}
#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    fn CVPixelBufferRelease(buffer: *mut CVBuffer);
}

/// CoreVideo's opaque `__CVBuffer`, named only so `msg_send!` knows the return type of the mask call.
#[repr(C)]
struct CVBuffer {
    _private: [u8; 0],
}
unsafe impl RefEncode for CVBuffer {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CVBuffer", &[]));
}

const REQUEST: &std::ffi::CStr = c"VNGenerateForegroundInstanceMaskRequest";

/// True when this macOS has the foreground mask request (macOS 14 or newer).
pub fn available() -> bool {
    AnyClass::get(REQUEST).is_some()
}

/// PNG bytes of the image with everything but the foreground subjects made transparent.
pub fn cut_out(path: &Path) -> Result<Vec<u8>, String> {
    // Runs on worker threads, which have no autorelease pool of their own.
    objc2::rc::autoreleasepool(|_| run(path))
}

fn run(path: &Path) -> Result<Vec<u8>, String> {
    let class = AnyClass::get(REQUEST).ok_or("background removal needs macOS 14 or newer")?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let dict_class = AnyClass::get(c"NSDictionary").ok_or("Foundation is not available")?;
    let array_class = AnyClass::get(c"NSArray").ok_or("Foundation is not available")?;
    let options: Retained<AnyObject> = unsafe { msg_send![dict_class, dictionary] };
    let handler_class = AnyClass::get(c"VNImageRequestHandler").ok_or("Vision is not available")?;
    let handler: Retained<AnyObject> = unsafe {
        let alloc: Allocated<AnyObject> = msg_send![handler_class, alloc];
        msg_send![alloc, initWithURL: &*url, options: &*options]
    };
    let request: Retained<AnyObject> = unsafe { msg_send![class, new] };
    let requests: Retained<AnyObject> = unsafe { msg_send![array_class, arrayWithObject: &*request] };
    let mut error: *mut NSError = std::ptr::null_mut();
    let ok: bool = unsafe { msg_send![&*handler, performRequests: &*requests, error: &mut error] };
    if !ok {
        return Err(describe(error, "Vision could not read the image"));
    }
    let results: Option<Retained<AnyObject>> = unsafe { msg_send![&*request, results] };
    let observation: Option<Retained<AnyObject>> = results.and_then(|r| unsafe { msg_send![&*r, firstObject] });
    let observation = observation.ok_or("no subject found in the image")?;
    let instances: Retained<AnyObject> = unsafe { msg_send![&*observation, allInstances] };
    let count: usize = unsafe { msg_send![&*instances, count] };
    if count == 0 {
        return Err("no subject found in the image".into());
    }
    let mut error: *mut NSError = std::ptr::null_mut();
    // Follows the CF "generate" rule: the pixel buffer is ours to release.
    let buffer: *mut CVBuffer = unsafe {
        msg_send![&*observation, generateMaskedImageOfInstances: &*instances, fromRequestHandler: &*handler, croppedToInstancesExtent: false, error: &mut error]
    };
    if buffer.is_null() {
        return Err(describe(error, "Vision could not cut out the subject"));
    }
    let png = png_of(buffer);
    unsafe { CVPixelBufferRelease(buffer) };
    png
}

/// A CVPixelBuffer as PNG bytes, alpha kept.
fn png_of(buffer: *mut CVBuffer) -> Result<Vec<u8>, String> {
    let ci_class = AnyClass::get(c"CIImage").ok_or("CoreImage is not available")?;
    let rep_class = AnyClass::get(c"NSCIImageRep").ok_or("AppKit is not available")?;
    let image: Option<Retained<AnyObject>> = unsafe { msg_send![ci_class, imageWithCVPixelBuffer: buffer] };
    let image = image.ok_or("cannot read the cut-out picture")?;
    let rep: Option<Retained<AnyObject>> = unsafe { msg_send![rep_class, imageRepWithCIImage: &*image] };
    let rep = rep.ok_or("cannot draw the cut-out picture")?;
    // NSBitmapImageFileTypePNG = 4. NSCIImageRep cannot encode itself, so draw it into a bitmap rep first.
    let size: objc2_foundation::NSSize = unsafe { msg_send![&*rep, size] };
    let bitmap_class = AnyClass::get(c"NSBitmapImageRep").ok_or("AppKit is not available")?;
    let image_class = AnyClass::get(c"NSImage").ok_or("AppKit is not available")?;
    let ns_image: Retained<AnyObject> = unsafe {
        let alloc: Allocated<AnyObject> = msg_send![image_class, alloc];
        msg_send![alloc, initWithSize: size]
    };
    let _: () = unsafe { msg_send![&*ns_image, addRepresentation: &*rep] };
    let tiff: Option<Retained<AnyObject>> = unsafe { msg_send![&*ns_image, TIFFRepresentation] };
    let bitmap: Option<Retained<AnyObject>> = tiff.and_then(|t| unsafe { msg_send![bitmap_class, imageRepWithData: &*t] });
    let bitmap = bitmap.ok_or("cannot make the cut-out picture")?;
    let props: Retained<AnyObject> = unsafe { msg_send![AnyClass::get(c"NSDictionary").ok_or("Foundation is not available")?, dictionary] };
    let data: Option<Retained<AnyObject>> = unsafe { msg_send![&*bitmap, representationUsingType: 4usize, properties: &*props] };
    let data = data.ok_or("cannot make the PNG")?;
    let len: usize = unsafe { msg_send![&*data, length] };
    let ptr: *const std::ffi::c_void = unsafe { msg_send![&*data, bytes] };
    if ptr.is_null() || len == 0 {
        return Err("the cut-out picture is empty".into());
    }
    Ok(unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len) }.to_vec())
}

fn describe(error: *mut NSError, fallback: &str) -> String {
    if error.is_null() {
        return fallback.to_string();
    }
    let text = unsafe { (*error).localizedDescription().to_string() };
    format!("{fallback}: {text}")
}
