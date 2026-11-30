//! The child that reads a stranger's picture for the upscale job
//! (ai-router-upscale-job-2026-11-01.md).
//!
//! The router never decodes an image itself: a crafted file is read here, by
//! a program the router starts as a converter (`ai_router_core::converter`: the
//! converter user, an emptied environment, no network, a workspace of its
//! own). This is the only place of the crate that uses the `image` crate; a test of
//! `guards` keeps it so.
//!
//! One run is one command, the file it reads handed over as a descriptor
//! (`--fd`), the files it writes named in the workspace it runs in (its
//! working directory), and its answer a line of JSON on stdout. A failure is
//! the last line of stderr, a code: `unreadable`, `too_large` or `failed`.
//!
//! ```text
//! ai_router_image size    --fd N
//!     -> {"width": W, "height": H}                 (from the header alone)
//! ai_router_image prepare --fd N --max-pixels P --out input.png --alpha alpha.png
//!     -> {"width": W, "height": H, "alpha": bool}   (the picture upright, as 8-bit RGB;
//!                                                    its alpha, when it has one, as a grey PNG)
//! ai_router_image copy    --fd N --max-edge E --out copy.jpg
//!     -> {"width": W, "height": H}                 (the picture upright and no larger than E on its
//!                                                    longer side, as a JPEG: what a model is shown)
//! ai_router_image copy    --fd N --max-edge E --format png [--matte V] --out copy.png
//!     -> {"width": W, "height": H}                 (the same as a PNG: with its alpha when it has one that is not opaque everywhere, or,
//!                                                    with `--matte V` (0 to 255), laid on grey V as 8-bit RGB;
//!                                                    for an engine that wants the alpha or a flat picture)
//! ai_router_image merge   --image output.png --alpha alpha.png --out final.png
//!     -> {"width": W, "height": H}                 (the alpha put back on the model's output)
//! ```

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, GrayImage, ImageDecoder, ImageReader, Limits, RgbaImage};
use std::fs::File;
use std::io::{BufWriter, Cursor, Read};
use std::os::fd::FromRawFd;
use std::path::Path;

/// The largest file read whole into memory to decode.
const FILE_MAX_BYTES: u64 = 256 * 1024 * 1024;
/// The most a side of the picture may be, and the most the decoder may
/// allocate for it (the limits the calling app's own decode runs under).
const SIDE_MAX: u32 = 32 * 1024;
const PREPARE_ALLOC_MAX: u64 = 2 * 1024 * 1024 * 1024;
/// What the model's output may take to be read again: it is up to 4 times a
/// side of the picture that was let in.
const MERGE_ALLOC_MAX: u64 = 6 * 1024 * 1024 * 1024;

/// Why a run failed: the code it ends with.
#[derive(Debug, PartialEq, Eq)]
enum Failure {
    /// The bytes are not a picture this reads.
    Unreadable,
    /// The picture is larger than it was told to take.
    TooLarge,
    /// Something of this machine's (a file would not be written).
    Failed,
}

impl Failure {
    fn code(&self) -> &'static str {
        match self {
            Failure::Unreadable => "unreadable",
            Failure::TooLarge => "too_large",
            Failure::Failed => "failed",
        }
    }
}

impl From<image::ImageError> for Failure {
    fn from(error: image::ImageError) -> Self {
        match error {
            image::ImageError::Limits(_) => Failure::TooLarge,
            image::ImageError::IoError(_) => Failure::Failed,
            _ => Failure::Unreadable,
        }
    }
}

impl From<std::io::Error> for Failure {
    fn from(_: std::io::Error) -> Self {
        Failure::Failed
    }
}

fn limits(max_alloc: u64, side: Option<u32>) -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = side;
    limits.max_image_height = side;
    limits.max_alloc = Some(max_alloc);
    limits
}

/// What a command line asks for.
#[derive(Debug, Default)]
struct Asked {
    command: String,
    fd: Option<i32>,
    max_pixels: Option<u64>,
    out: Option<String>,
    alpha: Option<String>,
    image: Option<String>,
    max_edge: Option<u32>,
    /// `copy`: `png` or `jpeg` (the default).
    format: Option<String>,
    /// `copy` as a PNG: the grey (0 to 255) a transparent picture is laid on.
    matte: Option<u8>,
}

fn parse(args: &[String]) -> Result<Asked, String> {
    let mut asked = Asked::default();
    let mut iter = args.iter();
    asked.command = iter.next().ok_or("no command")?.clone();
    while let Some(flag) = iter.next() {
        let mut value = || iter.next().cloned().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--fd" => asked.fd = Some(value()?.parse().map_err(|_| "--fd is a number".to_string())?),
            "--max-pixels" => asked.max_pixels = Some(value()?.parse().map_err(|_| "--max-pixels is a number".to_string())?),
            "--out" => asked.out = Some(value()?),
            "--alpha" => asked.alpha = Some(value()?),
            "--image" => asked.image = Some(value()?),
            "--max-edge" => asked.max_edge = Some(value()?.parse().map_err(|_| "--max-edge is a number".to_string())?),
            "--format" => asked.format = Some(value()?),
            "--matte" => asked.matte = Some(value()?.parse().map_err(|_| "--matte is a number from 0 to 255".to_string())?),
            other => return Err(format!("no such flag: {other}")),
        }
    }
    Ok(asked)
}

/// A name in the working directory: one component, not a path.
fn local_name(name: &str) -> Result<&str, Failure> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err(Failure::Failed);
    }
    Ok(name)
}

/// The bytes of the file handed over as descriptor `fd`, if they are no more
/// than [`FILE_MAX_BYTES`].
fn read_input(fd: i32) -> Result<Vec<u8>, Failure> {
    if fd < 0 {
        return Err(Failure::Failed);
    }
    // SAFETY: the parent hands this descriptor over for this run and nothing else
    // in the process holds it.
    let file = unsafe { File::from_raw_fd(fd) };
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > FILE_MAX_BYTES {
        return Err(Failure::TooLarge);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(FILE_MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > FILE_MAX_BYTES {
        return Err(Failure::TooLarge);
    }
    Ok(bytes)
}

fn reader(bytes: &[u8], limits: Limits) -> Result<ImageReader<Cursor<&[u8]>>, Failure> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    reader.limits(limits);
    Ok(reader)
}

/// The sides of the picture, from its header.
fn size(bytes: &[u8]) -> Result<(u32, u32), Failure> {
    Ok(reader(bytes, limits(PREPARE_ALLOC_MAX, Some(SIDE_MAX)))?.into_dimensions()?)
}

/// A PNG written to a new file `name` in `dir` (never over something there,
/// never through a link).
fn write_png(dir: &Path, name: &str, image: &DynamicImage) -> Result<(), Failure> {
    let file = std::fs::OpenOptions::new().write(true).create_new(true).open(dir.join(local_name(name)?))?;
    // The pictures this writes are large, and a model's output is read next:
    // the fast setting.
    let encoder = PngEncoder::new_with_quality(BufWriter::new(file), CompressionType::Fast, PngFilter::Adaptive);
    image.write_with_encoder(encoder)?;
    Ok(())
}

/// The picture upright and as the model reads it, and its alpha set aside.
fn prepare(bytes: &[u8], max_pixels: u64, dir: &Path, out: &str, alpha_name: &str) -> Result<(u32, u32, bool), Failure> {
    let mut decoder = reader(bytes, limits(PREPARE_ALLOC_MAX, Some(SIDE_MAX)))?.into_decoder()?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > max_pixels {
        return Err(Failure::TooLarge);
    }
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    let (width, height) = (image.width(), image.height());
    // An alpha channel that is opaque everywhere has nothing to put back.
    let alpha = if image.color().has_alpha() {
        let rgba = image.to_rgba8();
        let values: Vec<u8> = rgba.pixels().map(|pixel| pixel[3]).collect();
        (!values.iter().all(|value| *value == 255)).then(|| GrayImage::from_raw(width, height, values)).flatten()
    } else {
        None
    };
    write_png(dir, out, &DynamicImage::ImageRgb8(image.to_rgb8()))?;
    let has_alpha = alpha.is_some();
    if let Some(alpha) = alpha {
        write_png(dir, alpha_name, &DynamicImage::ImageLuma8(alpha))?;
    }
    Ok((width, height, has_alpha))
}

/// The alpha of `alpha_bytes` (resized to the picture) put on `image_bytes`.
fn merge(image_bytes: &[u8], alpha_bytes: &[u8], dir: &Path, out: &str) -> Result<(u32, u32), Failure> {
    let image = reader(image_bytes, limits(MERGE_ALLOC_MAX, None))?.decode()?;
    let alpha = reader(alpha_bytes, limits(MERGE_ALLOC_MAX, None))?.decode()?.to_luma8();
    let (width, height) = (image.width(), image.height());
    let alpha = if alpha.dimensions() == (width, height) { alpha } else { image::imageops::resize(&alpha, width, height, FilterType::Lanczos3) };
    let mut rgba: RgbaImage = image.to_rgba8();
    for (pixel, alpha) in rgba.pixels_mut().zip(alpha.pixels()) {
        pixel[3] = alpha[0];
    }
    write_png(dir, out, &DynamicImage::ImageRgba8(rgba))?;
    Ok((width, height))
}

/// How `copy` writes the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CopyAs {
    /// A JPEG; an alpha channel is dropped (what is transparent shows as black).
    Jpeg,
    /// A PNG, 8-bit, with its alpha if it has one that is not opaque everywhere (else RGB).
    Png,
    /// A PNG, 8-bit RGB, the picture laid on this grey.
    PngOnGrey(u8),
}

impl CopyAs {
    fn of(format: Option<&str>, matte: Option<u8>) -> Result<Self, Failure> {
        match (format.unwrap_or("jpeg"), matte) {
            ("jpeg", None) => Ok(CopyAs::Jpeg),
            ("png", None) => Ok(CopyAs::Png),
            ("png", Some(grey)) => Ok(CopyAs::PngOnGrey(grey)),
            _ => Err(Failure::Failed),
        }
    }
}

/// `image` laid on the grey `grey`: each channel is `c * a + grey * (1 - a)`.
fn on_grey(image: &DynamicImage, grey: u8) -> image::RgbImage {
    let rgba = image.to_rgba8();
    let mut out = image::RgbImage::new(rgba.width(), rgba.height());
    for (target, pixel) in out.pixels_mut().zip(rgba.pixels()) {
        let alpha = u32::from(pixel[3]);
        for channel in 0..3 {
            target[channel] = ((u32::from(pixel[channel]) * alpha + u32::from(grey) * (255 - alpha) + 127) / 255) as u8;
        }
    }
    out
}

/// The picture upright, no larger than `max_edge` on its longer side, in a
/// new file `out` of `dir` (a JPEG, or a PNG: [`CopyAs`]): what a model is
/// shown of a picture, decoded and encoded again here so that what reaches the
/// model is not what a stranger wrote.
fn copy(bytes: &[u8], max_edge: u32, dir: &Path, out: &str, how: CopyAs) -> Result<(u32, u32), Failure> {
    if max_edge == 0 || max_edge > SIDE_MAX {
        return Err(Failure::Failed);
    }
    let mut decoder = reader(bytes, limits(PREPARE_ALLOC_MAX, Some(SIDE_MAX)))?.into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    match how {
        CopyAs::Jpeg => {
            let rgb = shrink(image, max_edge).to_rgb8();
            let file = std::fs::OpenOptions::new().write(true).create_new(true).open(dir.join(local_name(out)?))?;
            rgb.write_with_encoder(JpegEncoder::new_with_quality(BufWriter::new(file), 85))?;
            Ok((rgb.width(), rgb.height()))
        }
        CopyAs::Png => {
            // An alpha that is opaque everywhere says nothing and is not sent: an engine that reads "has an
            // alpha" as "is cut out already" would skip its own background removal (trellis2-remove-background-2026-11-30.md).
            let kept = if image.color().has_alpha() && !opaque_everywhere(&image) { shrunk_with_alpha(&image, max_edge) } else { shrink(DynamicImage::ImageRgb8(image.to_rgb8()), max_edge) };
            write_png(dir, out, &kept)?;
            Ok((kept.width(), kept.height()))
        }
        CopyAs::PngOnGrey(grey) => {
            // Laid on the grey first, and shrunk after: a transparent edge shrunk with its colour under it
            // would pull that colour (usually black) into the edge.
            let flat = shrink(DynamicImage::ImageRgb8(on_grey(&image, grey)), max_edge);
            write_png(dir, out, &flat)?;
            Ok((flat.width(), flat.height()))
        }
    }
}

/// Whether every pixel of `image` is opaque (a picture with no alpha is).
fn opaque_everywhere(image: &DynamicImage) -> bool {
    match image {
        DynamicImage::ImageLumaA8(pixels) => pixels.pixels().all(|pixel| pixel[1] == u8::MAX),
        DynamicImage::ImageRgba8(pixels) => pixels.pixels().all(|pixel| pixel[3] == u8::MAX),
        DynamicImage::ImageLumaA16(pixels) => pixels.pixels().all(|pixel| pixel[1] == u16::MAX),
        DynamicImage::ImageRgba16(pixels) => pixels.pixels().all(|pixel| pixel[3] == u16::MAX),
        DynamicImage::ImageRgba32F(pixels) => pixels.pixels().all(|pixel| pixel[3] >= 1.0),
        other if other.color().has_alpha() => other.to_rgba8().pixels().all(|pixel| pixel[3] == u8::MAX),
        _ => true,
    }
}

/// `image` shrunk to `max_edge` on its longer side, if it is longer.
fn shrink(image: DynamicImage, max_edge: u32) -> DynamicImage {
    if image.width().max(image.height()) > max_edge {
        image.resize(max_edge, max_edge, FilterType::Triangle)
    } else {
        image
    }
}

/// A picture with an alpha, kept as 8-bit RGBA and shrunk to `max_edge` if it is longer: **premultiplied
/// first** (in floating point, so a faint alpha loses nothing), shrunk, and divided by the alpha again. Shrunk
/// as it is, the colour that lies under a transparent pixel (usually black) would be pulled into the edge.
fn shrunk_with_alpha(image: &DynamicImage, max_edge: u32) -> DynamicImage {
    if image.width().max(image.height()) <= max_edge {
        return DynamicImage::ImageRgba8(image.to_rgba8());
    }
    let mut float = image.to_rgba32f();
    for pixel in float.pixels_mut() {
        let alpha = pixel[3];
        pixel[0] *= alpha;
        pixel[1] *= alpha;
        pixel[2] *= alpha;
    }
    let mut small = DynamicImage::ImageRgba32F(float).resize(max_edge, max_edge, FilterType::Triangle).to_rgba32f();
    for pixel in small.pixels_mut() {
        let alpha = pixel[3];
        if alpha > 0.0 {
            for channel in 0..3 {
                pixel[channel] = (pixel[channel] / alpha).clamp(0.0, 1.0);
            }
        }
    }
    DynamicImage::ImageRgba8(DynamicImage::ImageRgba32F(small).to_rgba8())
}

/// A file of `dir`, read whole (its size is the model's to bound; the decode
/// of it is under [`MERGE_ALLOC_MAX`]).
fn read_named(dir: &Path, name: &str) -> Result<Vec<u8>, Failure> {
    Ok(std::fs::read(dir.join(local_name(name)?))?)
}

/// The working directory: where the files this reads and writes are.
const HERE: &str = ".";

fn run(asked: &Asked) -> Result<String, Failure> {
    let (fd, here) = (asked.fd.ok_or(Failure::Failed), Path::new(HERE));
    match asked.command.as_str() {
        "size" => {
            let (width, height) = size(&read_input(fd?)?)?;
            Ok(format!("{{\"width\":{width},\"height\":{height}}}"))
        }
        "prepare" => {
            let max_pixels = asked.max_pixels.ok_or(Failure::Failed)?;
            let (out, alpha) = (asked.out.as_deref().ok_or(Failure::Failed)?, asked.alpha.as_deref().ok_or(Failure::Failed)?);
            let (width, height, has_alpha) = prepare(&read_input(fd?)?, max_pixels, here, out, alpha)?;
            Ok(format!("{{\"width\":{width},\"height\":{height},\"alpha\":{has_alpha}}}"))
        }
        "copy" => {
            let (max_edge, out) = (asked.max_edge.ok_or(Failure::Failed)?, asked.out.as_deref().ok_or(Failure::Failed)?);
            let how = CopyAs::of(asked.format.as_deref(), asked.matte)?;
            let (width, height) = copy(&read_input(fd?)?, max_edge, here, out, how)?;
            Ok(format!("{{\"width\":{width},\"height\":{height}}}"))
        }
        "merge" => {
            let (image, alpha, out) = (asked.image.as_deref().ok_or(Failure::Failed)?, asked.alpha.as_deref().ok_or(Failure::Failed)?, asked.out.as_deref().ok_or(Failure::Failed)?);
            let (width, height) = merge(&read_named(here, image)?, &read_named(here, alpha)?, here, out)?;
            Ok(format!("{{\"width\":{width},\"height\":{height}}}"))
        }
        _ => Err(Failure::Failed),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = match parse(&args) {
        Ok(asked) => run(&asked),
        Err(_) => Err(Failure::Failed),
    };
    match outcome {
        Ok(answer) => println!("{answer}"),
        Err(failure) => {
            eprintln!("{}", failure.code());
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn png_of(image: &DynamicImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_command_line_is_read_and_a_wrong_one_is_refused() {
        let args = |text: &str| text.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        let asked = parse(&args("prepare --fd 3 --max-pixels 100 --out a.png --alpha b.png")).unwrap();
        assert_eq!((asked.command.as_str(), asked.fd, asked.max_pixels, asked.out.as_deref(), asked.alpha.as_deref()), ("prepare", Some(3), Some(100), Some("a.png"), Some("b.png")));
        assert!(parse(&args("prepare --fd x")).is_err());
        assert!(parse(&args("prepare --nothing 1")).is_err());
        assert!(parse(&args("prepare --fd")).is_err());
        assert!(parse(&[]).is_err());
    }

    #[test]
    fn only_a_plain_name_is_a_name_in_the_working_directory() {
        for bad in ["", ".", "..", "a/b", "/etc/passwd", "../x"] {
            assert_eq!(local_name(bad), Err(Failure::Failed), "{bad:?}");
        }
        assert_eq!(local_name("input.png"), Ok("input.png"));
    }

    /// A directory of the test's own, removed when it is dropped.
    struct Dir(std::path::PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("ai-router-image-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Dir(path)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_size_is_read_from_the_header_and_a_stranger_is_unreadable() {
        let picture = png_of(&DynamicImage::ImageRgb8(image::RgbImage::new(7, 5)));
        assert_eq!(size(&picture), Ok((7, 5)));
        assert_eq!(size(b"not a picture at all"), Err(Failure::Unreadable));
    }

    #[test]
    fn a_picture_past_the_pixels_it_was_told_to_take_is_too_large_and_nothing_is_written() {
        let picture = png_of(&DynamicImage::ImageRgb8(image::RgbImage::new(10, 10)));
        let dir = Dir::new("large");
        assert_eq!(prepare(&picture, 99, &dir.0, "input.png", "alpha.png").err(), Some(Failure::TooLarge));
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
        assert_eq!(prepare(&picture, 100, &dir.0, "input.png", "alpha.png"), Ok((10, 10, false)));
        assert!(!dir.0.join("alpha.png").exists(), "no alpha to set aside");
    }

    #[test]
    fn a_file_is_never_written_over_another() {
        let picture = png_of(&DynamicImage::ImageRgb8(image::RgbImage::new(2, 2)));
        let dir = Dir::new("over");
        std::fs::write(dir.0.join("input.png"), b"there").unwrap();
        assert_eq!(prepare(&picture, 100, &dir.0, "input.png", "alpha.png").err(), Some(Failure::Failed));
        assert_eq!(std::fs::read(dir.0.join("input.png")).unwrap(), b"there");
    }

    #[test]
    fn an_alpha_that_is_opaque_everywhere_is_not_set_aside() {
        let picture = png_of(&DynamicImage::ImageRgba8(RgbaImage::from_pixel(3, 3, Rgba([1, 2, 3, 255]))));
        let dir = Dir::new("opaque");
        assert_eq!(prepare(&picture, 100, &dir.0, "input.png", "alpha.png"), Ok((3, 3, false)));
        assert!(!dir.0.join("alpha.png").exists());
    }

    #[test]
    fn the_alpha_is_set_aside_and_put_back_at_the_size_of_the_output() {
        let mut picture = RgbaImage::from_pixel(4, 4, Rgba([10, 20, 30, 255]));
        picture.put_pixel(0, 0, Rgba([10, 20, 30, 0]));
        let dir = Dir::new("alpha");
        assert_eq!(prepare(&png_of(&DynamicImage::ImageRgba8(picture)), 1000, &dir.0, "input.png", "alpha.png"), Ok((4, 4, true)));
        // The model's output is twice the size, here a plain enlargement.
        let enlarged = image::open(dir.0.join("input.png")).unwrap().resize_exact(8, 8, FilterType::Nearest);
        write_png(&dir.0, "output.png", &enlarged).unwrap();
        assert_eq!(merge(&read_named(&dir.0, "output.png").unwrap(), &read_named(&dir.0, "alpha.png").unwrap(), &dir.0, "final.png"), Ok((8, 8)));
        let merged = image::open(dir.0.join("final.png")).unwrap().to_rgba8();
        assert_eq!(merged.dimensions(), (8, 8));
        assert_eq!(merged.get_pixel(0, 0)[3], 0, "the clear corner stays clear");
        assert_eq!(merged.get_pixel(7, 7), &Rgba([10, 20, 30, 255]));
    }
}
