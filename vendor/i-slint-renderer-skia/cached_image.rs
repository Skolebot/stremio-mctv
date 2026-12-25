// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

use crate::PhysicalSize;
use i_slint_core::graphics::{
    Image, ImageCacheKey, ImageInner, IntRect, IntSize, OpaqueImage, OpaqueImageVTable,
    Rgba8Pixel, SharedImageBuffer, SharedPixelBuffer, cache as core_cache,
};
use i_slint_core::items::ImageFit;
use i_slint_core::lengths::{LogicalSize, ScaleFactor};

struct SkiaCachedImage {
    image: skia_safe::Image,
    cache_key: ImageCacheKey,
}

i_slint_core::OpaqueImageVTable_static! {
    static SKIA_CACHED_IMAGE_VT for SkiaCachedImage
}

impl OpaqueImage for SkiaCachedImage {
    fn size(&self) -> IntSize {
        IntSize::new(self.image.width() as u32, self.image.height() as u32)
    }

    fn cache_key(&self) -> ImageCacheKey {
        self.cache_key.clone()
    }
}

pub(crate) fn as_skia_image(
    image: Image,
    target_size_fn: &dyn Fn() -> LogicalSize,
    image_fit: ImageFit,
    scale_factor: ScaleFactor,
    canvas: &skia_safe::Canvas,
    surface: Option<&dyn crate::Surface>,
) -> Option<skia_safe::Image> {
    let image_inner: &ImageInner = (&image).into();
    match image_inner {
        ImageInner::None => None,
        // STREMIO TV PATCH: a card's picture is made once, see `lately`.
        ImageInner::EmbeddedImage {
            buffer: SharedImageBuffer::RGBA8(pixels),
            cache_key: ImageCacheKey::EmbeddedData(address),
        } if *address == pixels.as_bytes().as_ptr() as usize => lately(pixels),
        ImageInner::EmbeddedImage { buffer, cache_key } => {
            let result = image_buffer_to_skia_image(buffer);
            if let Some(img) = result.as_ref() {
                core_cache::replace_cached_image(
                    cache_key.clone(),
                    ImageInner::BackendStorage(vtable::VRc::into_dyn(vtable::VRc::new(
                        SkiaCachedImage {
                            image: img.clone(),
                            cache_key: cache_key.clone(),
                        },
                    ))),
                )
            }
            result
        }
        ImageInner::Svg(svg) => {
            // Query target_width/height here again to ensure that changes will invalidate the item rendering cache.
            let svg_size = svg.size();
            let fit = i_slint_core::graphics::fit(
                image_fit,
                target_size_fn() * scale_factor,
                IntRect::from_size(svg_size.cast()),
                scale_factor,
                Default::default(), // We only care about the size, so alignments don't matter
                Default::default(),
            );
            let target_size = PhysicalSize::new(
                svg_size.cast::<f32>().width * fit.source_to_target_x,
                svg_size.cast::<f32>().height * fit.source_to_target_y,
            );
            let pixels = match svg.render(Some(target_size.cast())).ok()? {
                SharedImageBuffer::RGB8(_) => unreachable!(),
                SharedImageBuffer::RGBA8(_) => unreachable!(),
                SharedImageBuffer::RGBA8Premultiplied(pixels) => pixels,
            };

            let image_info = skia_safe::ImageInfo::new(
                skia_safe::ISize::new(pixels.width() as i32, pixels.height() as i32),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );

            skia_safe::images::raster_from_data(
                &image_info,
                skia_safe::Data::new_copy(pixels.as_bytes()),
                pixels.width() as usize * 4,
            )
        }
        ImageInner::StaticTextures(_) => todo!(),
        ImageInner::BackendStorage(x) => vtable::VRc::borrow(x)
            .downcast::<SkiaCachedImage>()
            .map(|x| x.image.clone()),
        ImageInner::BorrowedOpenGLTexture(texture) => {
            surface.and_then(|surface| surface.import_opengl_texture(canvas, texture))
        }
        ImageInner::NineSlice(n) => as_skia_image(
            n.image(),
            target_size_fn,
            ImageFit::Preserve,
            scale_factor,
            canvas,
            surface,
        ),
        #[cfg(feature = "unstable-wgpu-29")]
        ImageInner::WGPUTexture(any_wgpu_texture) => {
            surface.and_then(|surface| surface.import_wgpu_texture(canvas, any_wgpu_texture))
        }
        #[allow(unreachable_patterns)]
        _ => None,
    }
}

/// STREMIO TV PATCH: the pictures drawn lately, of those made with `Image::from_rgba8_kept`.
///
/// The renderer keeps an image with the item that shows it. Rows of posters are made anew
/// each time they scroll into view, so all their pictures were copied and sent to the
/// graphics card again, in the middle of the scrolling. The same `skia_safe::Image` keeps
/// its texture, so it is enough to give out the same one again.
#[derive(Default)]
struct Lately {
    images: std::collections::HashMap<usize, Kept>,
    bytes: usize,
    clock: u64,
}

struct Kept {
    image: skia_safe::Image,
    /// Held so that no other picture can come to lie at the same address.
    pixels: SharedPixelBuffer<Rgba8Pixel>,
    used: u64,
}

const LATELY_BYTES: usize = 96 * 1024 * 1024;

thread_local! {
    static LATELY: std::cell::RefCell<Lately> = Default::default();
}

pub(crate) fn forget_lately() {
    LATELY.with_borrow_mut(|lately| *lately = Default::default());
}

fn lately(pixels: &SharedPixelBuffer<Rgba8Pixel>) -> Option<skia_safe::Image> {
    let bytes = pixels.as_bytes().len();
    if bytes == 0 {
        return None;
    }
    LATELY.with_borrow_mut(|lately| {
        lately.clock += 1;
        let (key, clock) = (pixels.as_bytes().as_ptr() as usize, lately.clock);
        if let Some(kept) = lately.images.get_mut(&key)
            && kept.pixels.size() == pixels.size()
        {
            kept.used = clock;
            return Some(kept.image.clone());
        }
        let image = image_buffer_to_skia_image(&SharedImageBuffer::RGBA8(pixels.clone()))?;
        let kept = Kept {
            image: image.clone(),
            pixels: pixels.clone(),
            used: clock,
        };
        lately.bytes += bytes;
        if let Some(old) = lately.images.insert(key, kept) {
            lately.bytes -= old.pixels.as_bytes().len();
        }
        if lately.bytes > LATELY_BYTES {
            // The older half goes, so that this doesn't happen at every picture.
            let mut ages = lately.images.values().map(|kept| kept.used).collect::<Vec<_>>();
            ages.sort_unstable();
            let middle = ages[ages.len() / 2];
            lately.images.retain(|_, kept| kept.used >= middle);
            lately.bytes = lately.images.values().map(|kept| kept.pixels.as_bytes().len()).sum();
        }
        Some(image)
    })
}

fn image_buffer_to_skia_image(buffer: &SharedImageBuffer) -> Option<skia_safe::Image> {
    let (data, bpl, size, color_type, alpha_type) = match buffer {
        SharedImageBuffer::RGB8(pixels) => {
            // RGB888 with one byte per component is not supported by Skia right now. Convert once to RGBA8 :-(
            let rgba = pixels
                .as_bytes()
                .chunks(3)
                .flat_map(|rgb| IntoIterator::into_iter([rgb[0], rgb[1], rgb[2], 255]))
                .collect::<Vec<u8>>();
            (
                skia_safe::Data::new_copy(&rgba),
                pixels.width() as usize * 4,
                pixels.size(),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Unpremul,
            )
        }
        SharedImageBuffer::RGBA8(pixels) => (
            skia_safe::Data::new_copy(pixels.as_bytes()),
            pixels.width() as usize * 4,
            pixels.size(),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Unpremul,
        ),
        SharedImageBuffer::RGBA8Premultiplied(pixels) => (
            skia_safe::Data::new_copy(pixels.as_bytes()),
            pixels.width() as usize * 4,
            pixels.size(),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
        ),
    };
    let image_info = skia_safe::ImageInfo::new(
        skia_safe::ISize::new(size.width as i32, size.height as i32),
        color_type,
        alpha_type,
        None,
    );
    skia_safe::images::raster_from_data(&image_info, data, bpl)
}
