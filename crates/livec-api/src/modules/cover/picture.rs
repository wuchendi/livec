//! Turns what a host sends into a small JPEG.

use std::io::Cursor;

use image::{
    DynamicImage, ImageDecoder, ImageError, ImageReader, ImageResult, Limits, Rgb, RgbImage,
    codecs::jpeg::JpegEncoder,
    error::{LimitError, LimitErrorKind},
    imageops::FilterType,
};

/// The largest size that is stored.
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const QUALITY: u8 = 85;

const MAX_SIDE: u32 = 10_000;
const MAX_PIXELS: u64 = 25_000_000;
/// For the decoded picture. Covers `MAX_PIXELS` with 4 bytes each.
const MAX_BYTES: u64 = 128 << 20;

/// Takes JPEG, PNG and WebP, told by their content. What they claim to need is checked before anything is decoded. The
/// result has no metadata, so the orientation is applied and transparent parts become white.
pub(super) fn convert(data: &[u8]) -> ImageResult<Vec<u8>> {
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(MAX_SIDE), Some(MAX_SIDE));
    limits.max_alloc = Some(MAX_BYTES);
    let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS || decoder.total_bytes() > MAX_BYTES {
        return Err(ImageError::Limits(LimitError::from_kind(LimitErrorKind::DimensionError)));
    }

    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    let mut picture = DynamicImage::ImageRgb8(flatten(picture));
    if picture.width() > WIDTH || picture.height() > HEIGHT {
        picture = picture.resize(WIDTH, HEIGHT, FilterType::Triangle);
    }
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, QUALITY).encode_image(&picture)?;
    Ok(jpeg)
}

/// Puts the picture on white.
fn flatten(picture: DynamicImage) -> RgbImage {
    if !picture.color().has_alpha() {
        return picture.into_rgb8();
    }
    let picture = picture.into_rgba8();
    RgbImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [red, green, blue, alpha] = picture.get_pixel(x, y).0.map(u32::from);
        let mix = |color: u32| u8::try_from((color * alpha + 255 * (255 - alpha)) / 255).unwrap_or(u8::MAX);
        Rgb([mix(red), mix(green), mix(blue)])
    })
}

#[cfg(test)]
mod tests {
    use image::{ImageFormat, Rgba, RgbaImage};

    use super::*;

    fn encode(picture: &DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut data = Cursor::new(vec![]);
        picture.write_to(&mut data, format).unwrap();
        data.into_inner()
    }

    /// Red on the left, blue on the right.
    fn two_colors(width: u32, height: u32) -> DynamicImage {
        RgbImage::from_fn(width, height, |x, _| if x < width / 2 { Rgb([255, 0, 0]) } else { Rgb([0, 0, 255]) }).into()
    }

    fn read(jpeg: &[u8]) -> RgbImage {
        assert_eq!(image::guess_format(jpeg).unwrap(), ImageFormat::Jpeg);
        image::load_from_memory(jpeg).unwrap().into_rgb8()
    }

    fn is_near(color: Rgb<u8>, expected: [u8; 3]) -> bool {
        color.0.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 12)
    }

    #[test]
    fn three_formats_become_jpeg() {
        for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
            let picture = read(&convert(&encode(&two_colors(64, 48), format)).unwrap());
            assert_eq!(picture.dimensions(), (64, 48), "{format:?} is not enlarged");
            assert!(is_near(*picture.get_pixel(8, 8), [255, 0, 0]) && is_near(*picture.get_pixel(56, 8), [0, 0, 255]));
        }
    }

    #[test]
    fn everything_else_is_refused() {
        let png = encode(&two_colors(64, 48), ImageFormat::Png);
        let webp = encode(&two_colors(64, 48), ImageFormat::WebP);
        let cases: [(&str, &[u8]); 8] = [
            ("nothing", b""),
            ("SVG", b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>"),
            ("a script", b"<script>alert(1)</script>"),
            ("GIF", b"GIF89a\x01\x00\x01\x00\x00\x00\x00;"),
            ("only the start of a JPEG", b"\xff\xd8\xff\xe0\x00\x10JFIF"),
            ("a JPEG with a script", b"\xff\xd8\xff<script>alert(1)</script>"),
            ("half a PNG", &png[..png.len() / 2]),
            ("half a WebP", &webp[..webp.len() / 2]),
        ];
        for (name, data) in cases {
            assert!(convert(data).is_err(), "{name}");
        }
    }

    /// A PNG that ends after its header.
    fn header(width: u32, height: u32, depth: u8) -> Vec<u8> {
        let mut data = encode(&two_colors(2, 2), ImageFormat::Png);
        data[16..20].copy_from_slice(&width.to_be_bytes());
        data[20..24].copy_from_slice(&height.to_be_bytes());
        data[24] = depth;
        let mut crc = u32::MAX;
        for byte in &data[12..29] {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
            }
        }
        data[29..33].copy_from_slice(&(!crc).to_be_bytes());
        data
    }

    #[test]
    fn huge_pictures_are_refused_by_their_header() {
        let is_too_large = |width, height, depth| match convert(&header(width, height, depth)) {
            Err(ImageError::Limits(_)) => true,
            Err(_) => false,
            Ok(_) => panic!("there are no pixels"),
        };
        for (width, height, depth) in [(60_000, 60_000, 8), (5001, 5000, 8), (10_001, 1, 8), (1, 10_001, 8), (5000, 5000, 16)] {
            assert!(is_too_large(width, height, depth), "{width} x {height}, {depth} bits");
        }
        assert!(!is_too_large(3000, 2000, 8), "fails while decoding");
    }

    #[test]
    fn large_pictures_shrink_into_the_frame() {
        for (size, expected) in [((2560, 1440), (1280, 720)), ((1500, 300), (1280, 256)), ((400, 1440), (200, 720))] {
            let jpeg = convert(&encode(&two_colors(size.0, size.1), ImageFormat::Jpeg)).unwrap();
            assert_eq!(read(&jpeg).dimensions(), expected);
        }
    }

    #[test]
    fn metadata_is_gone_and_its_orientation_applied() {
        // Orientation 6: the camera was held upright. With a comment that must not survive
        let exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0secret place";
        let jpeg = encode(&two_colors(64, 48), ImageFormat::Jpeg);
        let mut data = jpeg[..2].to_vec();
        data.extend([0xff, 0xe1]);
        data.extend(u16::try_from(exif.len() + 2).unwrap().to_be_bytes());
        data.extend(exif);
        data.extend(&jpeg[2..]);

        let converted = convert(&data).unwrap();
        let picture = read(&converted);
        assert_eq!(picture.dimensions(), (48, 64));
        assert!(is_near(*picture.get_pixel(8, 8), [255, 0, 0]) && is_near(*picture.get_pixel(8, 56), [0, 0, 255]));
        for text in [&b"Exif"[..], b"secret"] {
            assert!(data.windows(text.len()).any(|part| part == text));
            assert!(!converted.windows(text.len()).any(|part| part == text));
        }
    }

    #[test]
    fn transparent_parts_become_white() {
        let picture = RgbaImage::from_fn(64, 48, |x, _| if x < 32 { Rgba([0, 0, 0, 0]) } else { Rgba([0, 0, 0, 128]) });
        let picture = read(&convert(&encode(&picture.into(), ImageFormat::Png)).unwrap());
        assert!(is_near(*picture.get_pixel(8, 8), [255; 3]) && is_near(*picture.get_pixel(56, 8), [127; 3]));
    }
}
