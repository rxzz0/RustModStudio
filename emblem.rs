use image::{DynamicImage, RgbaImage};

pub fn trim_transparent_padding(image: RgbaImage) -> DynamicImage {
    let (width, height) = image.dimensions();
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for (x, y, _) in image
        .enumerate_pixels()
        .filter(|(_, _, pixel)| pixel[3] >= 32)
    {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + 1);
        bottom = bottom.max(y + 1);
    }

    let image = DynamicImage::ImageRgba8(image);
    if right <= left || bottom <= top {
        return image;
    }

    // Keep a small margin around the visible shape for translucent antialiasing.
    let left = left.saturating_sub(3);
    let top = top.saturating_sub(3);
    let right = (right + 3).min(width);
    let bottom = (bottom + 3).min(height);
    image.crop_imm(left, top, right - left, bottom - top)
}
