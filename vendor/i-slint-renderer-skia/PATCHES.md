# Changes to `i-slint-renderer-skia` for Stremio TV

- `glass.rs` (new) and its call in `itemrenderer.rs`, `draw_border_rectangle`: a rectangle whose
  background is a linear gradient at 1234 degrees is painted as Liquid Glass. `rg "STREMIO TV PATCH"`.
- `cached_image.rs`, `lately`: pictures made with `Image::from_rgba8_kept` keep their `skia_safe::Image`, and with it their texture,
  when the item that shows them is made anew (rows of a `ListView` that scroll back into view).
