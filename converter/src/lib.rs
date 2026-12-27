use image::{
    codecs::{
        bmp::BmpDecoder,
        gif::GifDecoder,
        jpeg::{JpegDecoder, JpegEncoder},
        png::PngDecoder,
        tiff::TiffDecoder,
        webp::WebPDecoder,
    },
    AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, Limits,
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
    Bmp,
    Tiff,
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
        Ok(ImageFormat::Bmp) => decode(BmpDecoder::new(src).map_err(decode_error)?)?,
        Ok(ImageFormat::Tiff) => {
            // The image crate decodes the first page; refuse to discard other pages.
            let pages = tiff::decoder::Decoder::new(src.clone())
                .map_err(|e| format!("Could not read the TIFF: {e}"))?;
            if pages.more_images() {
                return Err("Multi-page TIFF is not supported.".into());
            }
            decode(TiffDecoder::new(src).map_err(decode_error)?)?
        }
        Ok(ImageFormat::Gif) => {
            let mut decoder = GifDecoder::new(src).map_err(decode_error)?;
            check_dimensions(decoder.dimensions())?;
            decoder.set_limits(limits()).map_err(decode_error)?;
            let mut frames = decoder.into_frames();
            let first = frames
                .next()
                .ok_or("The GIF has no image frames.")?
                .map_err(decode_error)?;
            if frames.next().transpose().map_err(decode_error)?.is_some() {
                return Err("Animated GIF is not supported.".into());
            }
            DynamicImage::ImageRgba8(first.into_buffer())
        }
        _ => return Err("Choose a PNG, JPEG, WebP, BMP, TIFF, or static GIF image.".into()),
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
        Format::Tiff => {
            let image = match image {
                DynamicImage::ImageLumaA8(_) => DynamicImage::ImageRgba8(image.into_rgba8()),
                DynamicImage::ImageLumaA16(_) => DynamicImage::ImageRgba16(image.into_rgba16()),
                other => other,
            };
            image.write_to(&mut output, ImageFormat::Tiff)
        }
        Format::Bmp | Format::Webp => {
            let image = if image.color().has_alpha() {
                DynamicImage::ImageRgba8(image.into_rgba8())
            } else {
                DynamicImage::ImageRgb8(image.into_rgb8())
            };
            let target = if matches!(format, Format::Bmp) {
                ImageFormat::Bmp
            } else {
                ImageFormat::WebP
            };
            image.write_to(&mut output, target)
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

fn check_dimensions((w, h): (u32, u32)) -> Result<(), String> {
    if w > MAX_DIMENSION || h > MAX_DIMENSION || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(
            "Images must be at most 12,000 pixels per side and 32 megapixels total.".into(),
        );
    }
    Ok(())
}

fn decode(mut decoder: impl ImageDecoder) -> Result<DynamicImage, String> {
    check_dimensions(decoder.dimensions())?;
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
            (Format::Bmp, ImageFormat::Bmp),
            (Format::Tiff, ImageFormat::Tiff),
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
    fn static_gif_converts_to_all_outputs_and_animation_is_rejected() {
        let mut gif = Vec::new();
        let rgba = image::RgbaImage::from_pixel(8, 8, image::Rgba([50, 100, 150, 255]));
        image::codecs::gif::GifEncoder::new(&mut gif)
            .encode_frame(image::Frame::new(rgba.clone()))
            .unwrap();
        for format in [
            Format::Png,
            Format::Jpeg,
            Format::Webp,
            Format::Bmp,
            Format::Tiff,
        ] {
            let output = convert(&gif, format, 90).unwrap();
            let decoded = image::load_from_memory(&output).unwrap().into_rgba8();
            let pixel = decoded.get_pixel(0, 0).0;
            assert_eq!(decoded.dimensions(), (8, 8));
            assert!(pixel
                .into_iter()
                .zip([50u8, 100, 150, 255])
                .all(|(x, y)| x.abs_diff(y) <= 3));
        }
        let mut animated = Vec::new();
        image::codecs::gif::GifEncoder::new(&mut animated)
            .encode_frames([image::Frame::new(rgba.clone()), image::Frame::new(rgba)])
            .unwrap();
        assert_eq!(
            convert(&animated, Format::Png, 90).unwrap_err(),
            "Animated GIF is not supported."
        );
    }

    #[test]
    fn rejects_multi_page_tiff() {
        let mut bytes = Cursor::new(Vec::new());
        let mut encoder = tiff::encoder::TiffEncoder::new(&mut bytes).unwrap();
        for value in [0, 200] {
            encoder
                .write_image::<tiff::encoder::colortype::Gray8>(2, 2, &[value; 4])
                .unwrap();
        }
        assert_eq!(
            convert(bytes.get_ref(), Format::Png, 90).unwrap_err(),
            "Multi-page TIFF is not supported."
        );
    }

    #[test]
    fn tiff_keeps_sixteen_bit_grayscale_with_alpha() {
        let pixels = image::ImageBuffer::from_pixel(2, 2, image::LumaA([32769_u16, 17000]));
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageLumaA16(pixels)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        let output = convert(bytes.get_ref(), Format::Tiff, 90).unwrap();
        let decoded = image::load_from_memory(&output).unwrap();
        assert_eq!(decoded.color(), image::ColorType::Rgba16);
        assert_eq!(
            decoded.into_rgba16().get_pixel(0, 0).0,
            [32769, 32769, 32769, 17000]
        );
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
