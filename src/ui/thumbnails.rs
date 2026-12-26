//! Photo and video thumbnails, decoded on background threads so scrolling never
//! stutters. Only tiles on screen ask for one, and the cache is capped, so
//! memory stays flat even with thousands of results.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};

use crate::media::{self, Category};

const WORKERS: usize = 3;
const MAX_CACHED: usize = 400;

type Key = (PathBuf, u32);

enum Entry {
    Pending,
    Ready(TextureHandle),
    Failed, // not decodable (a partial file, a missing codec, ...): the tile shows an icon
}

pub struct Thumbnails {
    cache: HashMap<Key, Entry>,
    order: VecDeque<Key>, // oldest first, for eviction
    jobs: Sender<Key>,
    done: Receiver<(Key, Option<ColorImage>)>,
}

impl Thumbnails {
    pub fn new(ctx: &Context) -> Self {
        let (jobs, job_rx) = mpsc::channel::<Key>();
        let (done_tx, done) = mpsc::channel();
        let job_rx = Arc::new(Mutex::new(job_rx));
        for _ in 0..WORKERS {
            let (job_rx, done_tx, ctx) = (Arc::clone(&job_rx), done_tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                // Take the next job; the lock is released before decoding.
                while let Ok(key) = {
                    let rx = job_rx.lock().unwrap();
                    rx.recv()
                } {
                    let image = decode(&key.0, key.1);
                    if done_tx.send((key, image)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self {
            cache: HashMap::new(),
            order: VecDeque::new(),
            jobs,
            done,
        }
    }

    /// Uploads finished thumbnails. Call once per frame.
    pub fn poll(&mut self, ctx: &Context) {
        while let Ok((key, image)) = self.done.try_recv() {
            if let Some(entry) = self.cache.get_mut(&key) {
                *entry = match image {
                    Some(image) => Entry::Ready(ctx.load_texture(
                        key.0.to_string_lossy(),
                        image,
                        TextureOptions::LINEAR,
                    )),
                    None => Entry::Failed,
                };
            }
        }
    }

    /// The thumbnail if ready; otherwise queues it and returns `None`.
    pub fn get(&mut self, path: &Path, max_side: u32) -> Option<&TextureHandle> {
        let key = (path.to_path_buf(), max_side);
        if !self.cache.contains_key(&key) {
            let _ = self.jobs.send(key.clone());
            self.cache.insert(key.clone(), Entry::Pending);
            self.order.push_back(key.clone());
            while self.order.len() > MAX_CACHED {
                if let Some(old) = self.order.pop_front() {
                    self.cache.remove(&old);
                }
            }
        }
        match self.cache.get(&key) {
            Some(Entry::Ready(texture)) => Some(texture),
            _ => None,
        }
    }

    /// True when nothing is waiting to be decoded.
    #[cfg(test)]
    pub fn idle(&self) -> bool {
        !self.cache.values().any(|e| matches!(e, Entry::Pending))
    }

    /// Forgets failures, so they're tried again. An edit's photo may be saved
    /// after the edit.
    pub fn retry_failed(&mut self) {
        self.cache
            .retain(|_, entry| !matches!(entry, Entry::Failed));
        self.order.retain(|key| self.cache.contains_key(key));
    }

    pub fn clear(&mut self) {
        self.cache.clear();
        self.order.clear();
    }
}

/// Apple's list of edits to a photo. It holds no picture itself.
const EDITS: &str = "aae";

/// Can a file with this extension have a thumbnail?
pub fn has_picture(ext: &str) -> bool {
    Category::from_ext(ext) == Category::Photos || media::is_video(ext) || ext == EDITS
}

fn decode(path: &Path, max_side: u32) -> Option<ColorImage> {
    let ext = media::extension_of(&path.to_string_lossy());
    if ext == EDITS {
        return decode(&edited_file(path)?, max_side);
    }
    if media::is_video(&ext) {
        return system::decode_video(path, max_side);
    }
    // JPEG, PNG, GIF in pure Rust; HEIC (most iPhone photos), AVIF and
    // camera RAW through the operating system's own decoder.
    decode_portable(path, max_side).or_else(|| system::decode(path, max_side))
}

/// The photo or video that `edits` belongs to: the one beside it with the same
/// name. `IMG_O1234.AAE` belongs to `IMG_1234` too.
fn edited_file(edits: &Path) -> Option<PathBuf> {
    let stem = edits.file_stem()?.to_str()?;
    let without_o = stem
        .strip_prefix("IMG_O")
        .map(|number| format!("IMG_{number}"));
    std::iter::once(stem)
        .chain(without_o.as_deref())
        .flat_map(|stem| {
            ["HEIC", "JPG", "JPEG", "PNG", "DNG", "MOV", "MP4"]
                .into_iter()
                .flat_map(move |ext| [ext.to_string(), ext.to_lowercase()])
                .map(move |ext| edits.with_file_name(format!("{stem}.{ext}")))
        })
        .find(|path| path.is_file())
}

fn decode_portable(path: &Path, max_side: u32) -> Option<ColorImage> {
    let image = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let thumb = image.thumbnail(max_side, max_side).to_rgba8();
    let size = [thumb.width() as usize, thumb.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, thumb.as_raw()))
}

/// The system's image decoders, for formats there's no good pure-Rust
/// decoder for.
mod system {
    use eframe::egui::ColorImage;
    use std::path::Path;
    #[cfg(not(windows))]
    use std::process::Command;

    /// Quick Look never finishes with a video that was cut short. Give up on
    /// it then, so the other thumbnails still come.
    #[cfg(not(windows))]
    const TIME_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

    /// Runs a converter that writes an image called `name` into the folder it
    /// is given, then reads that back.
    #[cfg(not(windows))]
    fn convert(
        max_side: u32,
        name: &str,
        converter: impl FnOnce(&Path) -> Command,
    ) -> Option<ColorImage> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder =
            std::env::temp_dir().join(format!("reclaimer-thumb-{}-{n}", std::process::id()));
        std::fs::create_dir(&folder).ok()?;
        let image = finishes(&mut converter(&folder))
            .then(|| super::decode_portable(&folder.join(name), max_side))
            .flatten();
        let _ = std::fs::remove_dir_all(&folder);
        image
    }

    /// Runs `command` quietly. True if it succeeds within the time limit.
    #[cfg(not(windows))]
    fn finishes(command: &mut Command) -> bool {
        use std::process::Stdio;
        use std::time::{Duration, Instant};
        let command = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let Ok(mut child) = command.spawn() else {
            return false; // not installed
        };
        let started = Instant::now();
        while started.elapsed() < TIME_LIMIT {
            match child.try_wait() {
                Ok(Some(status)) => return status.success(),
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(_) => break,
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        false
    }

    /// macOS: `sips` reads HEIC, AVIF and camera RAW.
    #[cfg(target_os = "macos")]
    pub fn decode(path: &Path, max_side: u32) -> Option<ColorImage> {
        convert(max_side, "photo.jpg", |folder| {
            let mut sips = Command::new("/usr/bin/sips");
            sips.args(["-s", "format", "jpeg", "-Z", &max_side.to_string()])
                .arg(path)
                .arg("--out")
                .arg(folder.join("photo.jpg"));
            sips
        })
    }

    /// macOS: Quick Look, which names the picture after the video.
    #[cfg(target_os = "macos")]
    pub fn decode_video(path: &Path, max_side: u32) -> Option<ColorImage> {
        let name = format!("{}.png", path.file_name()?.to_str()?);
        convert(max_side, &name, |folder| {
            let mut quick_look = Command::new("/usr/bin/qlmanage");
            quick_look
                .args(["-t", "-s", &max_side.to_string(), "-o"])
                .arg(folder)
                .arg(path);
            quick_look
        })
    }

    /// Linux: libheif's `heif-convert`, when installed.
    #[cfg(all(unix, not(target_os = "macos")))]
    pub fn decode(path: &Path, max_side: u32) -> Option<ColorImage> {
        let ext = path.extension()?.to_string_lossy().to_lowercase();
        if !matches!(ext.as_str(), "heic" | "heif" | "avif") {
            return None;
        }
        convert(max_side, "photo.jpg", |folder| {
            let mut heif_convert = Command::new("heif-convert");
            heif_convert.arg(path).arg(folder.join("photo.jpg"));
            heif_convert
        })
    }

    /// Linux: `ffmpegthumbnailer`, when installed.
    #[cfg(all(unix, not(target_os = "macos")))]
    pub fn decode_video(path: &Path, max_side: u32) -> Option<ColorImage> {
        convert(max_side, "video.png", |folder| {
            let mut thumbnailer = Command::new("ffmpegthumbnailer");
            thumbnailer
                .args(["-s", &max_side.to_string(), "-i"])
                .arg(path)
                .arg("-o")
                .arg(folder.join("video.png"));
            thumbnailer
        })
    }

    /// Windows: WIC, the system imaging library (HEIC needs Microsoft's free
    /// "HEIF Image Extensions", which most PCs have).
    #[cfg(windows)]
    pub fn decode(path: &Path, max_side: u32) -> Option<ColorImage> {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Foundation::GENERIC_READ;
        use windows::Win32::Graphics::Imaging::*;
        use windows::Win32::System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        };
        use windows::core::PCWSTR;

        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: plain COM calls on objects we create and own; `wide` is
        // NUL-terminated and outlives the call that reads it.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // per thread; fine to repeat
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let decoder = factory
                .CreateDecoderFromFilename(
                    PCWSTR(wide.as_ptr()),
                    None,
                    GENERIC_READ,
                    WICDecodeMetadataCacheOnDemand,
                )
                .ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            let (mut w, mut h) = (0u32, 0u32);
            frame.GetSize(&raw mut w, &raw mut h).ok()?;
            if w == 0 || h == 0 {
                return None;
            }
            let scale = (max_side as f64 / w.max(h) as f64).min(1.0);
            let (tw, th) = (
                ((w as f64 * scale).round() as u32).max(1),
                ((h as f64 * scale).round() as u32).max(1),
            );

            let scaler = factory.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(&frame, tw, th, WICBitmapInterpolationModeFant)
                .ok()?;
            let converter = factory.CreateFormatConverter().ok()?;
            converter
                .Initialize(
                    &scaler,
                    &GUID_WICPixelFormat32bppRGBA,
                    WICBitmapDitherTypeNone,
                    None::<&IWICPalette>,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
            let mut pixels = vec![0u8; (tw * th * 4) as usize];
            converter
                .CopyPixels(std::ptr::null(), tw * 4, &mut pixels)
                .ok()?;
            Some(ColorImage::from_rgba_unmultiplied(
                [tw as usize, th as usize],
                &pixels,
            ))
        }
    }

    /// Windows: the thumbnail Explorer shows.
    #[cfg(windows)]
    pub fn decode_video(path: &Path, max_side: u32) -> Option<ColorImage> {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Foundation::SIZE;
        use windows::Win32::Graphics::Gdi::{DeleteObject, HPALETTE};
        use windows::Win32::Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory, IWICPalette,
            WICBitmapDitherTypeNone, WICBitmapIgnoreAlpha, WICBitmapPaletteTypeCustom,
        };
        use windows::Win32::System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        };
        use windows::Win32::UI::Shell::{
            IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY,
        };
        use windows::core::PCWSTR;

        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let side = i32::try_from(max_side).ok()?;
        // SAFETY: plain COM calls on objects we create and own. `wide` is
        // NUL-terminated and outlives the call that reads it, and the bitmap
        // is deleted once, after WIC has copied it.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // per thread; fine to repeat
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let item: IShellItemImageFactory =
                SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
            let size = SIZE { cx: side, cy: side };
            // An error, not the generic icon, when there's no thumbnail.
            let bitmap = item.GetImage(size, SIIGBF_THUMBNAILONLY).ok()?;
            let copy =
                wic.CreateBitmapFromHBITMAP(bitmap, HPALETTE::default(), WICBitmapIgnoreAlpha);
            let _ = DeleteObject(bitmap.into());

            let converter = wic.CreateFormatConverter().ok()?;
            converter
                .Initialize(
                    &copy.ok()?,
                    &GUID_WICPixelFormat32bppRGBA,
                    WICBitmapDitherTypeNone,
                    None::<&IWICPalette>,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
            let (mut width, mut height) = (0_u32, 0_u32);
            converter.GetSize(&raw mut width, &raw mut height).ok()?;
            if width == 0 || height == 0 {
                return None;
            }
            let mut pixels = vec![0_u8; width as usize * height as usize * 4];
            converter
                .CopyPixels(std::ptr::null(), width * 4, &mut pixels)
                .ok()?;
            Some(ColorImage::from_rgba_unmultiplied(
                [width as usize, height as usize],
                &pixels,
            ))
        }
    }

    #[cfg(not(any(unix, windows)))]
    pub fn decode(_path: &Path, _max_side: u32) -> Option<ColorImage> {
        None
    }

    #[cfg(not(any(unix, windows)))]
    pub fn decode_video(_path: &Path, _max_side: u32) -> Option<ColorImage> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("testdata")
            .join(name)
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn heic_photos_get_thumbnails() {
        let thumb = decode(&fixture("photo.heic"), 320).expect("HEIC thumbnail");
        assert_eq!(thumb.size[0].max(thumb.size[1]), 320);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn videos_get_upright_thumbnails() {
        let thumb = decode(&fixture("video.mov"), 320).expect("video thumbnail");
        assert_eq!(thumb.size, [180, 320]); // recorded sideways
        let [r, g, b, _] = thumb.pixels[thumb.pixels.len() / 2].to_array();
        assert!(r > 200 && (90..170).contains(&g) && b < 60, "{r} {g} {b}");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_video_cut_short_does_not_hang() {
        let path = std::env::temp_dir().join(format!("reclaimer-cut-{}.mov", std::process::id()));
        let video = std::fs::read(fixture("video.mov")).unwrap();
        std::fs::write(&path, &video[..900]).unwrap();
        let started = std::time::Instant::now();
        assert!(decode(&path, 320).is_none());
        assert!(started.elapsed().as_secs() < 15);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn edits_show_the_photo_they_belong_to() {
        let folder = std::env::temp_dir().join(format!("reclaimer-edits-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let photo = folder.join("IMG_0001.png");
        image::RgbImage::from_pixel(40, 20, image::Rgb([200, 0, 0]))
            .save(&photo)
            .unwrap();
        for name in ["IMG_0001.AAE", "IMG_O0001.AAE"] {
            let thumb = decode(&folder.join(name), 20).expect(name);
            assert_eq!(thumb.size, [20, 10]);
        }
        assert!(decode(&folder.join("IMG_0002.AAE"), 20).is_none());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn failures_can_be_tried_again() {
        let folder = std::env::temp_dir().join(format!("reclaimer-retry-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let ctx = Context::default();
        let mut thumbnails = Thumbnails::new(&ctx);
        let edits = folder.join("IMG_0001.AAE");
        let load = |thumbnails: &mut Thumbnails| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            thumbnails.get(&edits, 20);
            while !thumbnails.idle() {
                assert!(std::time::Instant::now() < deadline, "timed out");
                std::thread::sleep(std::time::Duration::from_millis(5));
                thumbnails.poll(&ctx);
            }
            thumbnails.get(&edits, 20).is_some()
        };
        assert!(!load(&mut thumbnails), "no photo yet");
        image::RgbImage::new(40, 20)
            .save(folder.join("IMG_0001.png"))
            .unwrap();
        assert!(!load(&mut thumbnails), "failures are remembered");
        thumbnails.retry_failed();
        assert!(load(&mut thumbnails));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
