use image::{
    codecs::{
        jpeg::{JpegDecoder, JpegEncoder},
        png::PngDecoder,
        webp::WebPDecoder,
    },
    DynamicImage, ImageDecoder, ImageFormat, Limits,
};
use std::{
    fs::{File, OpenOptions},
    io::{BufWriter, Cursor, Read, Write},
    os::unix::fs::MetadataExt,
    path::Path,
};

const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DIMENSION: u32 = 12_000;
const MAX_PIXELS: u64 = 32_000_000;

#[derive(Clone, Copy, Debug)]
pub enum Format {
    Png,
    Jpeg,
    Webp,
}

pub fn convert_file(
    input: &Path,
    output: &Path,
    format: Format,
    quality: u8,
) -> Result<(), String> {
    let file = File::open(input).map_err(|e| format!("Could not open the source image: {e}"))?;
    let original = file
        .metadata()
        .map_err(|e| format!("Could not inspect the source image: {e}"))?;
    if !original.is_file() {
        return Err("Choose a regular image file.".into());
    }
    if original.len() > MAX_FILE_BYTES {
        return Err("Choose an image smaller than 64 MiB.".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read the source image: {e}"))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err("Choose an image smaller than 64 MiB.".into());
    }
    let encoded = convert(&bytes, format, quality)?;

    // Check the actual opened file (including hard links) before truncating it.
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(output)
        .map_err(|e| format!("Could not open the destination: {e}"))?;
    let destination = file
        .metadata()
        .map_err(|e| format!("Could not inspect the destination: {e}"))?;
    if !destination.is_file() {
        return Err("Choose a regular file as the destination.".into());
    }
    if original.dev() == destination.dev() && original.ino() == destination.ino() {
        return Err("Choose a different destination so the original is not overwritten.".into());
    }
    // Writing to the selected file works with save portals that don't grant access to siblings.
    file.set_len(0)
        .and_then(|_| {
            let mut writer = BufWriter::new(file);
            writer.write_all(&encoded)?;
            writer.flush()
        })
        .map_err(|e| {
            format!("Could not finish saving the image: {e}. The destination may be incomplete.")
        })
}

pub fn convert(bytes: &[u8], format: Format, quality: u8) -> Result<Vec<u8>, String> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err("Choose an image smaller than 64 MiB.".into());
    }
    if matches!(format, Format::Jpeg) && !(1..=100).contains(&quality) {
        return Err("JPEG quality must be between 1 and 100.".into());
    }
    let decode_error = |e| format!("Could not decode the image: {e}");
    let src = Cursor::new(bytes);
    let image = match image::guess_format(bytes) {
        Ok(ImageFormat::Png) => {
            let decoder = PngDecoder::with_limits(src, limits()).map_err(decode_error)?;
            if decoder.is_apng().map_err(decode_error)? {
                return Err("Animated PNG is not supported.".into());
            }
            decode(decoder)?
        }
        Ok(ImageFormat::Jpeg) => decode(JpegDecoder::new(src).map_err(decode_error)?)?,
        Ok(ImageFormat::WebP) => {
            let decoder = WebPDecoder::new(src).map_err(decode_error)?;
            if decoder.has_animation() {
                return Err("Animated WebP is not supported.".into());
            }
            decode(decoder)?
        }
        _ => return Err("Choose a PNG, JPEG, or static WebP image.".into()),
    };
    let mut output = Cursor::new(Vec::new());
    let result = match format {
        Format::Jpeg => {
            // JPEG has no alpha channel; composite transparent pixels on white.
            let rgba = image.into_rgba8();
            let rgb = image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
                let [r, g, b, a] = rgba.get_pixel(x, y).0;
                let a = u16::from(a);
                image::Rgb(
                    [r, g, b].map(|v| ((u16::from(v) * a + 255 * (255 - a) + 127) / 255) as u8),
                )
            });
            JpegEncoder::new_with_quality(&mut output, quality).encode_image(&rgb)
        }
        Format::Png => image.write_to(&mut output, ImageFormat::Png),
        Format::Webp => {
            let image = if image.color().has_alpha() {
                DynamicImage::ImageRgba8(image.into_rgba8())
            } else {
                DynamicImage::ImageRgb8(image.into_rgb8())
            };
            image.write_to(&mut output, ImageFormat::WebP)
        }
    };
    result.map_err(|e| format!("Could not encode the new image: {e}"))?;
    Ok(output.into_inner())
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(256 * 1024 * 1024);
    limits
}

fn decode(mut decoder: impl ImageDecoder) -> Result<DynamicImage, String> {
    let (w, h) = decoder.dimensions();
    if w > MAX_DIMENSION || h > MAX_DIMENSION || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(
            "Images must be at most 12,000 pixels per side and 32 megapixels total.".into(),
        );
    }
    let error = |e| format!("Could not decode the image: {e}");
    decoder.set_limits(limits()).map_err(error)?;
    let orientation = decoder.orientation().map_err(error)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(error)?;
    image.apply_orientation(orientation);
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn sample() -> Vec<u8> {
        let sample = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            8,
            8,
            image::Rgba([0, 0, 0, 0]),
        ));
        let mut bytes = Cursor::new(Vec::new());
        sample.write_to(&mut bytes, ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn converts_between_every_supported_pair() {
        let formats = [
            (Format::Png, ImageFormat::Png),
            (Format::Jpeg, ImageFormat::Jpeg),
            (Format::Webp, ImageFormat::WebP),
        ];
        for (source, _) in formats {
            let input = convert(&sample(), source, 90).unwrap();
            for (target, expected) in formats {
                let output = convert(&input, target, 90).unwrap();
                assert_eq!(image::guess_format(&output).unwrap(), expected);
                let pixels = image::load_from_memory(&output).unwrap().into_rgba8();
                assert_eq!(pixels.dimensions(), (8, 8));
                if expected == ImageFormat::Jpeg {
                    assert_eq!(pixels.get_pixel(0, 0).0, [255; 4]);
                } else if !matches!(source, Format::Jpeg) {
                    assert_eq!(pixels.get_pixel(0, 0).0[3], 0);
                }
            }
        }
    }

    #[test]
    fn rejects_bad_input_and_invalid_quality() {
        assert!(convert(b"not an image", Format::Png, 90).is_err());
        assert!(convert(&sample(), Format::Jpeg, 0).is_err());
    }

    #[test]
    fn preserves_source_and_existing_destination_on_conversion_error() -> std::io::Result<()> {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("image-ferry-{}-{id}", std::process::id()));
        fs::create_dir(&dir)?;
        let input = dir.join("original.png");
        let link = dir.join("hardlink.png");
        let output = dir.join("output.webp");
        let bytes = sample();
        fs::write(&input, &bytes)?;
        fs::hard_link(&input, &link)?;
        assert!(convert_file(&input, &input, Format::Png, 90).is_err());
        assert!(convert_file(&input, &link, Format::Png, 90).is_err());
        assert_eq!(fs::read(&input)?, bytes);
        fs::write(&output, b"existing")?;
        assert!(convert_file(&input, &output, Format::Jpeg, 0).is_err());
        assert_eq!(fs::read(&output)?, b"existing");
        convert_file(&input, &output, Format::Webp, 90).unwrap();
        assert_eq!(
            image::guess_format(&fs::read(&output)?).unwrap(),
            ImageFormat::WebP
        );
        fs::remove_dir_all(dir)
    }
}
