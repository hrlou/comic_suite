//! Non-destructive adjustments to decoded page pixels.

use crate::config::ImageAdjustments;
use image::RgbaImage;

pub(crate) fn excludes_adjustments(data: &[u8]) -> image::ImageResult<bool> {
    let cursor = || std::io::Cursor::new(data);
    match image::guess_format(data)? {
        image::ImageFormat::Gif => Ok(true),
        image::ImageFormat::Png => image::codecs::png::PngDecoder::new(cursor())?.is_apng(),
        image::ImageFormat::WebP => {
            Ok(image::codecs::webp::WebPDecoder::new(cursor())?.has_animation())
        }
        _ => Ok(false),
    }
}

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

    if let Some((low, high)) = limits {
        for pixel in image.pixels_mut().filter(|pixel| pixel[3] != 0) {
            let mut rgb = [0i32; 3];
            for (output, &channel) in rgb.iter_mut().zip(&pixel.0[..3]) {
                let stretched = ((i32::from(channel) - low) * 255 / (high - low)).clamp(0, 255);
                *output = ((stretched - 128) * 115 / 100 + 128).clamp(0, 255);
            }
            let luminance = (rgb[0] * 299 + rgb[1] * 587 + rgb[2] * 114) / 1000;
            for (channel, value) in pixel.0[..3].iter_mut().zip(rgb) {
                *channel = (luminance + (value - luminance) * 115 / 100).clamp(0, 255) as u8;
            }
        }
    }

    let manual_color = adjustments.brightness != 0
        || adjustments.contrast != 0
        || adjustments.gamma != 0
        || adjustments.saturation != 0
        || adjustments.warmth != 0;
    if manual_color {
        let exponent = 2.0_f32.powf(-f32::from(adjustments.gamma) / 100.0);
        let mut lookup = [[0u8; 256]; 3];
        for (channel, table) in lookup.iter_mut().enumerate() {
            let temperature = match channel {
                0 => i32::from(adjustments.warmth) * 32 / 100,
                2 => -i32::from(adjustments.warmth) * 32 / 100,
                _ => 0,
            };
            for (input, output) in table.iter_mut().enumerate() {
                let value =
                    input as i32 + temperature + i32::from(adjustments.brightness) * 128 / 100;
                let value = ((value - 128) * (100 + i32::from(adjustments.contrast)) / 100 + 128)
                    .clamp(0, 255);
                *output = if adjustments.gamma == 0 {
                    value as u8
                } else {
                    ((value as f32 / 255.0).powf(exponent) * 255.0).round() as u8
                };
            }
        }
        for pixel in image.pixels_mut().filter(|pixel| pixel[3] != 0) {
            let rgb = [
                i32::from(lookup[0][usize::from(pixel[0])]),
                i32::from(lookup[1][usize::from(pixel[1])]),
                i32::from(lookup[2][usize::from(pixel[2])]),
            ];
            let luminance = (rgb[0] * 299 + rgb[1] * 587 + rgb[2] * 114) / 1000;
            for (channel, value) in pixel.0[..3].iter_mut().zip(rgb) {
                *channel = (luminance
                    + (value - luminance) * (100 + i32::from(adjustments.saturation)) / 100)
                    .clamp(0, 255) as u8;
            }
        }
    }

    if adjustments.sharpening > 0 {
        sharpen(image, adjustments.sharpening);
    }
    if adjustments.invert {
        for pixel in image.pixels_mut().filter(|pixel| pixel[3] != 0) {
            for channel in &mut pixel.0[..3] {
                *channel = 255 - *channel;
            }
        }
    }
}

fn sharpen(image: &mut RgbaImage, strength: i16) {
    let source = image.clone();
    let (width, height) = source.dimensions();
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        if pixel[3] == 0 {
            continue;
        }
        let mut sums = [0i32; 3];
        let mut weight = 0i32;
        for (nx, ny) in [
            (x.saturating_sub(1), y),
            ((x + 1).min(width - 1), y),
            (x, y.saturating_sub(1)),
            (x, (y + 1).min(height - 1)),
        ] {
            let neighbor = source.get_pixel(nx, ny);
            let alpha = i32::from(neighbor[3]);
            weight += alpha;
            for (sum, &channel) in sums.iter_mut().zip(&neighbor.0[..3]) {
                *sum += i32::from(channel) * alpha;
            }
        }
        if weight > 0 {
            for (channel, sum) in pixel.0[..3].iter_mut().zip(sums) {
                let original = i32::from(*channel);
                *channel = (original + (original - sum / weight) * i32::from(strength) / 100)
                    .clamp(0, 255) as u8;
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
                ..ImageAdjustments::default()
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
                ..ImageAdjustments::default()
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
                ..ImageAdjustments::default()
            },
        );
        assert_eq!(*image.get_pixel(0, 0), Rgba([255, 255, 255, 255]));
        assert_eq!(*image.get_pixel(1, 0), Rgba([0, 0, 0, 255]));
    }

    #[test]
    fn full_range_page_gets_more_contrast_and_saturation() {
        let mut image = RgbaImage::from_raw(
            4,
            1,
            vec![
                0, 0, 0, 255, 255, 255, 255, 255, 80, 80, 80, 255, 160, 80, 50, 255,
            ],
        )
        .unwrap();
        apply(
            &mut image,
            ImageAdjustments {
                auto_color: true,
                invert: false,
                ..ImageAdjustments::default()
            },
        );
        assert_eq!(*image.get_pixel(0, 0), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(1, 0), Rgba([255, 255, 255, 255]));
        assert_eq!(*image.get_pixel(2, 0), Rgba([73, 73, 73, 255]));
        let colored = image.get_pixel(3, 0);
        assert!(colored[0] - colored[2] >= 140);
        assert_eq!(colored[3], 255);
    }

    fn adjusted_pixel(pixel: Rgba<u8>, adjustments: ImageAdjustments) -> Rgba<u8> {
        let mut image = RgbaImage::from_pixel(1, 1, pixel);
        apply(&mut image, adjustments);
        *image.get_pixel(0, 0)
    }

    #[test]
    fn brightness_contrast_and_gamma_move_tones_in_expected_directions() {
        let gray = Rgba([64, 64, 64, 128]);
        let sample = |brightness, contrast, gamma| {
            adjusted_pixel(
                gray,
                ImageAdjustments {
                    brightness,
                    contrast,
                    gamma,
                    ..ImageAdjustments::default()
                },
            )[0]
        };
        assert!(sample(50, 0, 0) > 64);
        assert!(sample(-50, 0, 0) < 64);
        assert!(sample(0, 50, 0) < 64);
        assert!(sample(0, -50, 0) > 64);
        assert!(sample(0, 0, 50) > 64);
        assert!(sample(0, 0, -50) < 64);
        for value in [0, 255] {
            let pixel = adjusted_pixel(
                Rgba([value, value, value, 42]),
                ImageAdjustments {
                    gamma: 100,
                    ..ImageAdjustments::default()
                },
            );
            assert_eq!(pixel, Rgba([value, value, value, 42]));
        }
    }

    #[test]
    fn saturation_and_white_balance_change_color_in_expected_directions() {
        let sample = |saturation, warmth| {
            adjusted_pixel(
                Rgba([160, 100, 60, 128]),
                ImageAdjustments {
                    saturation,
                    warmth,
                    ..ImageAdjustments::default()
                },
            )
        };
        let gray = sample(-100, 0);
        assert_eq!(gray[0], gray[1]);
        assert_eq!(gray[1], gray[2]);
        let vivid = sample(100, 0);
        assert!(vivid[0] - vivid[2] > 100);
        let warm = sample(0, 50);
        let cool = sample(0, -50);
        assert!(warm[0] > cool[0]);
        assert!(warm[2] < cool[2]);
        assert_eq!(warm[3], 128);
    }

    #[test]
    fn sharpening_increases_edge_contrast_without_transparent_color_bleed() {
        let mut image = RgbaImage::from_raw(
            3,
            1,
            vec![50, 50, 50, 255, 150, 150, 150, 128, 255, 0, 0, 0],
        )
        .unwrap();
        apply(
            &mut image,
            ImageAdjustments {
                sharpening: 100,
                ..ImageAdjustments::default()
            },
        );
        assert!(image.get_pixel(0, 0)[0] < 50);
        assert!(image.get_pixel(1, 0)[0] > 150);
        assert_eq!(image.get_pixel(1, 0)[0], image.get_pixel(1, 0)[1]);
        assert_eq!(*image.get_pixel(2, 0), Rgba([255, 0, 0, 0]));
        assert_eq!(image.get_pixel(1, 0)[3], 128);
    }

    #[test]
    fn combined_settings_invert_last_and_default_is_identity() {
        let source = RgbaImage::from_raw(2, 1, vec![10, 70, 150, 200, 200, 60, 20, 0]).unwrap();
        let mut unchanged = source.clone();
        apply(&mut unchanged, ImageAdjustments::default());
        assert_eq!(unchanged, source);
        let settings = ImageAdjustments {
            auto_color: true,
            brightness: 10,
            contrast: 20,
            saturation: 30,
            gamma: 40,
            warmth: 50,
            sharpening: 60,
            ..ImageAdjustments::default()
        };
        let mut normal = source.clone();
        apply(&mut normal, settings);
        let mut inverted = source;
        apply(
            &mut inverted,
            ImageAdjustments {
                invert: true,
                ..settings
            },
        );
        for channel in 0..3 {
            assert_eq!(
                inverted.get_pixel(0, 0)[channel],
                255 - normal.get_pixel(0, 0)[channel]
            );
        }
        assert_eq!(inverted.get_pixel(1, 0), normal.get_pixel(1, 0));
    }
}
