//! What iPadOS lacks or does its own way: no curl to download the networks (Foundation's URL loading does), no room
//! for BiRefNet (Vision finds the subject). Core ML runs the other networks (`coreml`).

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2_core_video::{
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    kCVPixelFormatType_OneComponent32Float,
};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSError, NSHTTPURLResponse, NSMutableURLRequest, NSString, NSURL, NSURLResponse,
    NSURLSession,
};
use objc2_vision::{VNGenerateForegroundInstanceMaskRequest, VNImageRequestHandler, VNRequest};

/// How much of a file each request asks for: what a failed one loses.
const PIECE: u64 = 16 << 20;

/// The bytes of `url` from `part`'s size on to `size`, appended to it; `progress` hears how many it has.
pub(crate) fn download(
    url: &str,
    part: &Path,
    size: u64,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64),
) -> Result<(), String> {
    let mut file = OpenOptions::new().create(true).append(true).open(part).map_err(|e| e.to_string())?;
    let mut have = part.metadata().map_err(|e| e.to_string())?.len();
    let mut failures = 0;
    while have < size {
        progress(have);
        let end = (have + PIECE).min(size) - 1;
        match piece(url, have, end, cancel) {
            Ok(bytes) => {
                file.write_all(&bytes).map_err(|e| e.to_string())?;
                have += bytes.len() as u64;
                failures = 0;
            }
            // Stopped.
            Err(why) if why.is_empty() => return Err(why),
            // The connection, lost a moment (the iPad went to sleep): again where it was.
            Err(why) => {
                failures += 1;
                if failures > 3 {
                    return Err(why);
                }
                std::thread::sleep(Duration::from_secs(failures));
            }
        }
    }
    Ok(())
}

/// Bytes `from`..=`to` of `url`; an empty error once cancelled.
fn piece(url: &str, from: u64, to: u64, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    let (tx, rx) = mpsc::channel();
    let task = autoreleasepool(|_| {
        let address = NSURL::URLWithString(&NSString::from_str(url)).ok_or("not an address")?;
        let request = NSMutableURLRequest::requestWithURL(&address);
        let range = NSString::from_str(&format!("bytes={from}-{to}"));
        request.setValue_forHTTPHeaderField(Some(&range), &NSString::from_str("Range"));
        let done = RcBlock::new(move |data: *mut NSData, response: *mut NSURLResponse, error: *mut NSError| {
            // SAFETY: Foundation's, valid for the call; each null or an object.
            let (data, response, error) = unsafe { (data.as_ref(), response.as_ref(), error.as_ref()) };
            let status =
                response.and_then(|r| (r as &AnyObject).downcast_ref::<NSHTTPURLResponse>()).map(|r| r.statusCode());
            let _ = tx.send(match (error, status) {
                (Some(e), _) => Err(e.localizedDescription().to_string()),
                // Only the bytes asked for.
                (None, Some(206)) => Ok(data.map(NSData::to_vec).unwrap_or_default()),
                (None, s) => Err(format!("the server answered {}", s.unwrap_or_default())),
            });
        });
        // SAFETY: the block only sends on a channel, from any thread.
        let task = unsafe { NSURLSession::sharedSession().dataTaskWithRequest_completionHandler(&request, &done) };
        task.resume();
        Ok::<_, String>(task)
    })?;
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(bytes) => {
                let bytes = bytes?;
                return if bytes.len() as u64 == to - from + 1 {
                    Ok(bytes)
                } else {
                    Err("the download broke off".into())
                };
            }
            Err(mpsc::RecvTimeoutError::Timeout) if cancel.load(Ordering::Relaxed) => {
                task.cancel();
                return Err(String::new());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err("the download stopped".into()),
        }
    }
}

/// What Vision takes for the subjects of `png`, an image of `w` × `h`: 0–1 a pixel, none if it finds nothing.
pub(crate) fn subject(png: &[u8], (w, h): (usize, usize)) -> Result<Vec<f32>, String> {
    let text = crate::coreml::text;
    autoreleasepool(|_| {
        let handler = VNImageRequestHandler::initWithData_options(
            VNImageRequestHandler::alloc(),
            &NSData::with_bytes(png),
            &NSDictionary::new(),
        );
        // SAFETY: Vision's, as documented.
        let request = unsafe { VNGenerateForegroundInstanceMaskRequest::new() };
        let requests = NSArray::from_slice(&[&**request as &VNRequest]);
        handler.performRequests_error(&requests).map_err(text)?;
        let Some(found) = unsafe { request.results() }.and_then(|r| r.firstObject()) else {
            return Ok(vec![0.0; w * h]);
        };
        let mask = unsafe {
            found.generateScaledMaskForImageForInstances_fromRequestHandler_error(&found.allInstances(), &handler)
        }
        .map_err(text)?;
        let (mw, mh) = (CVPixelBufferGetWidth(&mask), CVPixelBufferGetHeight(&mask));
        if (mw, mh) != (w, h) || CVPixelBufferGetPixelFormatType(&mask) != kCVPixelFormatType_OneComponent32Float {
            return Err("Vision gave a mask of another kind".into());
        }
        // SAFETY: the buffer's rows, locked for reading while they are copied.
        unsafe {
            CVPixelBufferLockBaseAddress(&mask, CVPixelBufferLockFlags::ReadOnly);
            let (base, stride) = (CVPixelBufferGetBaseAddress(&mask).cast::<u8>(), CVPixelBufferGetBytesPerRow(&mask));
            let row = |y: usize| std::slice::from_raw_parts(base.add(y * stride).cast::<f32>(), w);
            let out = (0..h).flat_map(row).copied().collect();
            CVPixelBufferUnlockBaseAddress(&mask, CVPixelBufferLockFlags::ReadOnly);
            Ok(out)
        }
    })
}
