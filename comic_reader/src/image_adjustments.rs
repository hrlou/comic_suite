//! Non-destructive adjustments to decoded page pixels.

use crate::config::ImageAdjustments;
use image::RgbaImage;

pub(crate) fn apply(image: &mut RgbaImage, adjustments: ImageAdjustments) {
    if adjustments == ImageAdjustments::default() {
        return;
    }
    let mut histogram = [0usize; 256];
    let mut count = 0usize;
    if adjustments.auto_color {
        for pixel in image.pixels().filter(|pixel| pixel[3] != 0) {
            let luminance =
                (u32::from(pixel[0]) * 299 + u32::from(pixel[1]) * 587 + u32::from(pixel[2]) * 114)
                    / 1000;
            histogram[luminance as usize] += 1;
            count += 1;
        }
    }

    let limits = if count > 0 {
        let cutoff = count / 100;
        let mut accumulated = 0;
        let low = histogram
            .iter()
            .position(|&n| {
                accumulated += n;
                accumulated > cutoff
            })
            .unwrap_or(0);
        accumulated = 0;
        let high = histogram
            .iter()
            .rposition(|&n| {
                accumulated += n;
                accumulated > cutoff
            })
            .unwrap_or(255);
        (high.saturating_sub(low) >= 16).then_some((low as i32, high as i32))
    } else {
        None
    };

    for pixel in image.pixels_mut().filter(|pixel| pixel[3] != 0) {
        for channel in &mut pixel.0[..3] {
            if let Some((low, high)) = limits {
                *channel = ((i32::from(*channel) - low) * 255 / (high - low)).clamp(0, 255) as u8;
            }
            if adjustments.invert {
                *channel = 255 - *channel;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn auto_color_stretches_contrast_and_preserves_alpha() {
        let mut image = RgbaImage::from_raw(
            3,
            1,
            vec![50, 50, 50, 255, 150, 150, 150, 128, 200, 30, 70, 0],
        )
        .unwrap();
        apply(
            &mut image,
            ImageAdjustments {
                auto_color: true,
                invert: false,
            },
        );
        assert_eq!(*image.get_pixel(0, 0), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(1, 0), Rgba([255, 255, 255, 128]));
        assert_eq!(*image.get_pixel(2, 0), Rgba([200, 30, 70, 0]));
    }

    #[test]
    fn inversion_follows_auto_color_and_uniform_images_are_not_stretched() {
        let mut image = RgbaImage::from_pixel(1, 1, Rgba([10, 20, 30, 42]));
        apply(
            &mut image,
            ImageAdjustments {
                auto_color: true,
                invert: true,
            },
        );
        assert_eq!(*image.get_pixel(0, 0), Rgba([245, 235, 225, 42]));
        let mut image =
            RgbaImage::from_raw(2, 1, vec![50, 50, 50, 255, 150, 150, 150, 255]).unwrap();
        apply(
            &mut image,
            ImageAdjustments {
                auto_color: true,
                invert: true,
            },
        );
        assert_eq!(*image.get_pixel(0, 0), Rgba([255, 255, 255, 255]));
        assert_eq!(*image.get_pixel(1, 0), Rgba([0, 0, 0, 255]));
    }
}
