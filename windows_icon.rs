use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder, RgbaImage, imageops};
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

#[path = "emblem.rs"]
mod emblem;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const ICON_SIZES: [u16; 11] = [16, 20, 24, 28, 32, 40, 48, 56, 64, 128, 256];

pub fn write_resource(source: &Path, destination: &Path) -> io::Result<()> {
    let mut reader = image::ImageReader::open(source)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let image =
        emblem::trim_transparent_padding(reader.decode().map_err(io::Error::other)?.into_rgba8());

    let mut output = File::create(destination)?;
    // A .res file begins with an empty resource header.
    write_entry(&mut output, 0, 0, &[])?;

    let mut group = Vec::new();
    group.extend_from_slice(&0_u16.to_le_bytes()); // Reserved.
    group.extend_from_slice(&1_u16.to_le_bytes()); // Icon group.
    group.extend_from_slice(&(ICON_SIZES.len() as u16).to_le_bytes());

    for (index, size) in ICON_SIZES.into_iter().enumerate() {
        let id = (index + 1) as u16;
        let edge = u32::from(size);
        let resized = image
            .resize(edge, edge, imageops::FilterType::Lanczos3)
            .into_rgba8();
        let mut square = RgbaImage::new(edge, edge);
        let x = i64::from((edge - resized.width()) / 2);
        let y = i64::from((edge - resized.height()) / 2);
        imageops::replace(&mut square, &resized, x, y);
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(square.as_raw(), edge, edge, ExtendedColorType::Rgba8)
            .map_err(io::Error::other)?;
        write_entry(&mut output, RT_ICON, id, &png)?;

        // Icon directory entries encode 256 as zero and refer to an RT_ICON ID.
        group.extend_from_slice(&[size as u8, size as u8, 0, 0]);
        group.extend_from_slice(&1_u16.to_le_bytes()); // Planes.
        group.extend_from_slice(&32_u16.to_le_bytes()); // Bits per pixel.
        group.extend_from_slice(&(png.len() as u32).to_le_bytes());
        group.extend_from_slice(&id.to_le_bytes());
    }

    write_entry(&mut output, RT_GROUP_ICON, 1, &group)
}

fn write_entry(output: &mut File, kind: u16, id: u16, data: &[u8]) -> io::Result<()> {
    output.write_all(&(data.len() as u32).to_le_bytes())?;
    output.write_all(&32_u32.to_le_bytes())?; // Header size with two ordinal identifiers.
    for value in [u16::MAX, kind, u16::MAX, id] {
        output.write_all(&value.to_le_bytes())?;
    }
    // Data version, memory flags, language, version and characteristics.
    output.write_all(&[0; 16])?;
    output.write_all(data)?;
    output.write_all(&[0; 3][..data.len().next_multiple_of(4) - data.len()])
}
