//! Product photos: file naming, decoding, resizing and storage.
//!
//! `products.photo` holds the file name of the detail image, e.g.
//! `3f2a…c9.webp`; the card thumbnail is `3f2a…c9-thumb.webp`. Photos loaded
//! through `import` may be any plain file name and have no separate thumbnail.

/// Largest upload accepted (the request body is limited to this).
pub const MAX_UPLOAD_BYTES: usize = 8 * 1024 * 1024;

/// True for the names this app generates: 32 hex characters + `.webp`.
pub fn is_generated(name: &str) -> bool {
    name.strip_suffix(".webp").is_some_and(|stem| {
        stem.len() == 32
            && stem
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    })
}

/// File of the small image shown in lists and cards.
pub fn thumb_name(detail: &str) -> String {
    match detail.strip_suffix(".webp") {
        Some(stem) if is_generated(detail) => format!("{stem}-thumb.webp"),
        _ => detail.to_string(),
    }
}

use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbImage};

/// Largest decoded picture we accept. Guards against "decompression bombs":
/// a tiny file that expands to gigabytes once decoded.
const MAX_SIDE: u32 = 8000;
const MAX_DECODE_BYTES: u64 = 256 * 1024 * 1024;

/// Bounding boxes (4:5 portrait). Pictures are never enlarged.
const DETAIL_BOX: (u32, u32) = (1200, 1500);
const THUMB_BOX: (u32, u32) = (640, 800);
const WEBP_QUALITY: f32 = 80.0;

/// Where files live. `uploads` is served publicly; `originals` never is,
/// because camera files carry EXIF data (GPS position, device) that must not leak.
#[derive(Debug, Clone)]
pub struct Paths {
    pub uploads: PathBuf,
    pub originals: PathBuf,
}

impl Paths {
    /// `UPLOADS_DIR` / `ORIGINALS_DIR`, defaulting to `uploads` and `database/originals`.
    pub fn from_env() -> Self {
        Self {
            uploads: std::env::var_os("UPLOADS_DIR")
                .map_or_else(|| "uploads".into(), PathBuf::from),
            originals: std::env::var_os("ORIGINALS_DIR")
                .map_or_else(|| "database/originals".into(), PathBuf::from),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PhotoError {
    #[error("not a JPEG, PNG or WebP image")]
    NotAnImage,
    #[error("image dimensions are too large")]
    TooLarge,
    #[error("could not encode the image")]
    Encode,
    #[error("could not write the files: {0}")]
    Io(#[from] std::io::Error),
}

/// The two WebP files made from one upload.
pub struct Processed {
    pub detail: Vec<u8>,
    pub thumb: Vec<u8>,
    /// Extension for the untouched original.
    pub original_ext: &'static str,
}

/// Decodes `bytes`, applies the EXIF rotation, and encodes the two sizes.
/// Everything the camera embedded (EXIF, GPS) is dropped by re-encoding.
pub fn process(bytes: &[u8]) -> Result<Processed, PhotoError> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| PhotoError::NotAnImage)?;
    let original_ext = match reader.format() {
        Some(ImageFormat::Jpeg) => "jpg",
        Some(ImageFormat::Png) => "png",
        Some(ImageFormat::WebP) => "webp",
        _ => return Err(PhotoError::NotAnImage),
    };
    let mut decoder = reader.into_decoder().map_err(|_| PhotoError::NotAnImage)?;
    let (w, h) = decoder.dimensions();
    if w > MAX_SIDE || h > MAX_SIDE {
        return Err(PhotoError::TooLarge);
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    decoder
        .set_limits(limits)
        .map_err(|_| PhotoError::TooLarge)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).map_err(|_| PhotoError::NotAnImage)?;
    img.apply_orientation(orientation);

    let rgb = flatten_on_white(&img);
    Ok(Processed {
        detail: encode(&rgb, DETAIL_BOX)?,
        thumb: encode(&rgb, THUMB_BOX)?,
        original_ext,
    })
}

/// Transparent pixels become white instead of black.
fn flatten_on_white(img: &DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    let mut out = RgbImage::new(rgba.width(), rgba.height());
    for (x, y, px) in rgba.enumerate_pixels() {
        let a = u32::from(px[3]);
        let mix = |c: u8| ((u32::from(c) * a + 255 * (255 - a)) / 255) as u8;
        out.put_pixel(x, y, image::Rgb([mix(px[0]), mix(px[1]), mix(px[2])]));
    }
    out
}

fn encode(rgb: &RgbImage, (max_w, max_h): (u32, u32)) -> Result<Vec<u8>, PhotoError> {
    let resized;
    let view = if rgb.width() > max_w || rgb.height() > max_h {
        resized = image::imageops::resize(
            rgb,
            scaled(rgb.width(), rgb.height(), max_w, max_h).0,
            scaled(rgb.width(), rgb.height(), max_w, max_h).1,
            FilterType::Lanczos3,
        );
        &resized
    } else {
        rgb
    };
    let (w, h) = view.dimensions();
    if w == 0 || h == 0 {
        return Err(PhotoError::Encode);
    }
    Ok(webp::Encoder::from_rgb(view.as_raw(), w, h)
        .encode(WEBP_QUALITY)
        .to_vec())
}

/// Size that fits inside the box, keeping the aspect ratio.
fn scaled(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let ratio = f64::min(
        f64::from(max_w) / f64::from(w),
        f64::from(max_h) / f64::from(h),
    );
    let fit = |side: u32| ((f64::from(side) * ratio).round() as u32).max(1);
    (fit(w), fit(h))
}

/// Writes the original (private) and both WebP files (public).
/// Returns the generated detail file name to store in `products.photo`.
pub fn store(paths: &Paths, p: &Processed, original: &[u8]) -> Result<String, PhotoError> {
    let mut raw = [0u8; 16];
    getrandom::fill(&mut raw).map_err(|_| PhotoError::Encode)?;
    let stem: String = raw.iter().map(|b| format!("{b:02x}")).collect();

    std::fs::create_dir_all(&paths.uploads)?;
    std::fs::create_dir_all(&paths.originals)?;
    std::fs::write(
        paths.originals.join(format!("{stem}.{}", p.original_ext)),
        original,
    )?;
    std::fs::write(paths.uploads.join(format!("{stem}-thumb.webp")), &p.thumb)?;
    let detail = format!("{stem}.webp");
    std::fs::write(paths.uploads.join(&detail), &p.detail)?;
    Ok(detail)
}

/// Deletes the public files of a replaced photo. Imported names are left
/// alone: they are the owner's own files, not ours to remove.
pub fn remove(uploads: &Path, detail: &str) {
    if !is_generated(detail) {
        return;
    }
    for name in [detail.to_string(), thumb_name(detail)] {
        if let Err(e) = std::fs::remove_file(uploads.join(&name))
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!("could not remove {name}: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_names_get_a_thumbnail() {
        let name = format!("{}.webp", "a1".repeat(16));
        assert!(is_generated(&name));
        assert_eq!(thumb_name(&name), format!("{}-thumb.webp", "a1".repeat(16)));
    }

    #[test]
    fn imported_names_are_used_as_they_are() {
        assert!(!is_generated("anillo-flor.jpg"));
        assert_eq!(thumb_name("anillo-flor.jpg"), "anillo-flor.jpg");
        assert_eq!(thumb_name("anillo.webp"), "anillo.webp");
        // Upper-case or wrong length is not one of ours.
        assert!(!is_generated(&format!("{}.webp", "A1".repeat(16))));
        assert!(!is_generated(&format!("{}.webp", "a1".repeat(15))));
    }

    fn sample(format: ImageFormat, w: u32, h: u32) -> Vec<u8> {
        let img = DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x % 255) as u8, (y % 255) as u8, 90])
        }));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    fn size_of(webp_bytes: &[u8]) -> (u32, u32) {
        let img = image::load_from_memory_with_format(webp_bytes, ImageFormat::WebP).unwrap();
        (img.width(), img.height())
    }

    #[test]
    fn big_photos_are_shrunk_to_fit_and_small_ones_are_not_enlarged() {
        let big = process(&sample(ImageFormat::Png, 2400, 3000)).unwrap();
        assert_eq!(size_of(&big.detail), (1200, 1500));
        assert_eq!(size_of(&big.thumb), (640, 800));
        let small = process(&sample(ImageFormat::Jpeg, 300, 200)).unwrap();
        assert_eq!(size_of(&small.detail), (300, 200));
        assert_eq!(size_of(&small.thumb), (300, 200));
        assert_eq!(small.original_ext, "jpg");
    }

    #[test]
    fn landscape_photos_keep_their_ratio() {
        let p = process(&sample(ImageFormat::Png, 3000, 1500)).unwrap();
        assert_eq!(size_of(&p.detail), (1200, 600));
    }

    #[test]
    fn anything_that_is_not_a_supported_image_is_refused() {
        assert!(matches!(process(b"hello"), Err(PhotoError::NotAnImage)));
        assert!(matches!(
            process(b"<svg xmlns='http://www.w3.org/2000/svg'/>"),
            Err(PhotoError::NotAnImage)
        ));
        assert!(matches!(process(&[]), Err(PhotoError::NotAnImage)));
        let mut truncated = sample(ImageFormat::Png, 50, 50);
        truncated.truncate(40);
        assert!(process(&truncated).is_err());
    }

    #[test]
    fn stored_files_get_generated_names_and_the_original_stays_private() {
        let dir = std::env::temp_dir().join(format!("svc-photos-{}", std::process::id()));
        let paths = Paths {
            uploads: dir.join("pub"),
            originals: dir.join("private"),
        };
        let raw = sample(ImageFormat::Png, 64, 64);
        let name = store(&paths, &process(&raw).unwrap(), &raw).unwrap();
        assert!(is_generated(&name));
        assert!(paths.uploads.join(&name).exists());
        assert!(paths.uploads.join(thumb_name(&name)).exists());
        let stem = name.trim_end_matches(".webp");
        assert!(paths.originals.join(format!("{stem}.png")).exists());
        assert!(
            !paths.uploads.join(format!("{stem}.png")).exists(),
            "original is not public"
        );
        remove(&paths.uploads, &name);
        assert!(
            !paths.uploads.join(&name).exists() && !paths.uploads.join(thumb_name(&name)).exists()
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn removing_an_imported_name_deletes_nothing() {
        let dir = std::env::temp_dir().join(format!("svc-keep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mine.jpg"), b"x").unwrap();
        remove(&dir, "mine.jpg");
        assert!(dir.join("mine.jpg").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn exif_rotation_is_applied() {
        // A 100x50 JPEG tagged "rotate 90° clockwise" (EXIF orientation 6).
        let jpeg = sample(ImageFormat::Jpeg, 100, 50);
        let mut exif: Vec<u8> = b"Exif\0\0II*\0".to_vec();
        exif.extend([8, 0, 0, 0]); // offset of the first IFD
        exif.extend([1, 0]); // one entry
        exif.extend([0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0]); // Orientation = 6
        exif.extend([0, 0, 0, 0]); // no next IFD
        let mut tagged = vec![0xFF, 0xD8, 0xFF, 0xE1];
        tagged.extend(((exif.len() + 2) as u16).to_be_bytes());
        tagged.extend(&exif);
        tagged.extend(&jpeg[2..]);
        let p = process(&tagged).unwrap();
        assert_eq!(size_of(&p.detail), (50, 100));
    }
}
