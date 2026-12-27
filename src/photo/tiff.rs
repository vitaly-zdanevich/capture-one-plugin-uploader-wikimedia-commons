//! Read TIFF directories by offset and render a small browser-compatible preview.
use super::{Location, Metadata};
use ::tiff::{
    ColorType,
    decoder::{Decoder, DecodingResult, IfdDecoder, ifd::Value},
    tags::{ExtraSamples, Tag},
};
use anyhow::{Context, Result, bail, ensure};
use std::io::{BufReader, Read, Seek};

/// The general EXIF reader would copy the entire TIFF, including pixel data.
pub(super) fn metadata(reader: impl Read + Seek) -> Result<Metadata> {
    let mut image = Decoder::new(reader).context("Cannot read this TIFF export.")?;
    // DNG is a TIFF container too. Don't publish a raw negative renamed to .tif.
    ensure!(
        image.image_ifd().find_entry(Tag::Unknown(50706)).is_none(),
        "Export the DNG as JPEG, PNG or TIFF."
    );
    let mut directory = |tag| {
        let offset = image.get_tag(tag).ok()?.into_ifd_pointer().ok()?;
        image.read_directory(offset).ok()
    };
    let exif = directory(Tag::ExifDirectory);
    let gps = directory(Tag::GpsDirectory);
    let date = exif.and_then(|dir| {
        image
            .read_directory_tags(&dir)
            .get_tag_ascii_string(Tag::Unknown(exif::Tag::DateTimeOriginal.number()))
            .ok()
    });
    let location = gps.and_then(|dir| coordinates(image.read_directory_tags(&dir)));
    Ok(Metadata {
        author: image.get_tag_ascii_string(Tag::Artist).ok(),
        description: image.get_tag_ascii_string(Tag::ImageDescription).ok(),
        date,
        location,
    })
}

fn coordinates(mut gps: IfdDecoder<'_>) -> Option<Location> {
    fn dms(value: Value) -> Option<[f64; 3]> {
        let Value::List(values) = value else {
            return None;
        };
        let mut parts = [0.; 3];
        if values.len() != parts.len() {
            return None;
        }
        for (part, value) in parts.iter_mut().zip(values) {
            let Value::Rational(n, d) = value else {
                return None;
            };
            *part = f64::from(n) / f64::from(d);
        }
        Some(parts)
    }
    let mut field = |tag: exif::Tag| gps.get_tag(Tag::Unknown(tag.number())).ok();
    Location::from_dms(
        dms(field(exif::Tag::GPSLatitude)?)?,
        &field(exif::Tag::GPSLatitudeRef)?.into_string().ok()?,
        dms(field(exif::Tag::GPSLongitude)?)?,
        &field(exif::Tag::GPSLongitudeRef)?.into_string().ok()?,
    )
}

/// Decode one strip or tile at a time, sampling at most 1024 pixels per side.
/// Only this local preview is reduced to 8 bits. Uploads stream the original file.
pub fn preview(file: std::fs::File) -> Result<Vec<u8>> {
    let mut image = Decoder::new(BufReader::new(file))?;
    let (width, height) = image.dimensions()?;
    ensure!(
        (1..=65_000).contains(&width) && (1..=65_000).contains(&height),
        "Unexpected TIFF dimensions."
    );
    let color = image.colortype()?;
    let extra = image
        .get_tag_unsigned(Tag::ExtraSamples)
        .ok()
        .and_then(ExtraSamples::from_u16);
    let output = match color {
        ColorType::Gray(_) => png::ColorType::Grayscale,
        ColorType::GrayA(_) => png::ColorType::GrayscaleAlpha,
        // The decoder reports grayscale with extra channels as Multiband.
        ColorType::Multiband { num_samples: 2, .. }
            if matches!(
                extra,
                Some(ExtraSamples::AssociatedAlpha | ExtraSamples::UnassociatedAlpha)
            ) =>
        {
            png::ColorType::GrayscaleAlpha
        }
        ColorType::RGB(_) | ColorType::CMYK(_) => png::ColorType::Rgb,
        ColorType::RGBA(_) => png::ColorType::Rgba,
        _ => bail!("Unsupported TIFF color space."),
    };
    let premultiplied = extra == Some(ExtraSamples::AssociatedAlpha)
        && matches!(
            output,
            png::ColorType::GrayscaleAlpha | png::ColorType::Rgba
        );
    let channels = usize::from(color.num_samples());
    let step = width.max(height).div_ceil(1024);
    let (w, h) = (width.div_ceil(step), height.div_ceil(step));
    let orientation = image.get_tag_u32(Tag::Orientation).unwrap_or(1);
    let (out_w, out_h) = if matches!(orientation, 5..=8) {
        (h, w)
    } else {
        (w, h)
    };
    let mut pixels = vec![0; (w * h) as usize * output.samples()];
    let (cw, ch) = image.chunk_dimensions();
    ensure!(cw > 0 && ch > 0, "Invalid TIFF chunk size.");
    for top in (0..height).step_by(ch as usize) {
        for left in (0..width).step_by(cw as usize) {
            let right = left.saturating_add(cw).min(width);
            let bottom = top.saturating_add(ch).min(height);
            if top.div_ceil(step) * step >= bottom || left.div_ceil(step) * step >= right {
                continue;
            }
            let index = top / ch * width.div_ceil(cw) + left / cw;
            let chunk = image.read_chunk(index)?;
            let len = match &chunk {
                DecodingResult::U8(data) => data.len(),
                DecodingResult::U16(data) => data.len(),
                _ => bail!("Expected 8-bit or 16-bit TIFF samples."),
            };
            let stride = right - left;
            ensure!(
                len == (stride * (bottom - top)) as usize * channels,
                "Unsupported TIFF channel layout."
            );
            for y in top.div_ceil(step)..bottom.div_ceil(step) {
                for x in left.div_ceil(step)..right.div_ceil(step) {
                    let src = ((y * step - top) * stride + (x * step - left)) as usize * channels;
                    let sample = |i: usize| match &chunk {
                        DecodingResult::U8(data) => data[src + i],
                        DecodingResult::U16(data) => (data[src + i] >> 8) as u8,
                        _ => unreachable!(),
                    };
                    // The preview PNG has no EXIF, so apply the orientation here.
                    let (dx, dy) = match orientation {
                        2 => (w - 1 - x, y),
                        3 => (w - 1 - x, h - 1 - y),
                        4 => (x, h - 1 - y),
                        5 => (y, x),
                        6 => (h - 1 - y, x),
                        7 => (h - 1 - y, w - 1 - x),
                        8 => (y, w - 1 - x),
                        _ => (x, y),
                    };
                    let dst = (dy * out_w + dx) as usize * output.samples();
                    for i in 0..output.samples() {
                        pixels[dst + i] = if matches!(color, ColorType::CMYK(_)) {
                            (u16::from(255 - sample(i)) * u16::from(255 - sample(3)) / 255) as u8
                        } else if premultiplied && i < channels - 1 {
                            // PNG stores color independently of opacity.
                            let alpha = u16::from(sample(channels - 1));
                            (u16::from(sample(i)) * 255 + alpha / 2)
                                .checked_div(alpha)
                                .unwrap_or(0)
                                .min(255) as u8
                        } else {
                            sample(i)
                        };
                    }
                }
            }
        }
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, out_w, out_h);
    encoder.set_color(output);
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(bytes)
}
