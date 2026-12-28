# Changes to `i-slint-renderer-skia` for Stremio TV

- `glass.rs` (new) and its call in `itemrenderer.rs`, `draw_border_rectangle`: a rectangle whose
  background is a linear gradient at 1234 degrees is painted as Liquid Glass. `rg "STREMIO TV PATCH"`.
- `cached_image.rs`, `lately`: pictures made with `Image::from_rgba8_kept` keep their `skia_safe::Image`, and with it their texture,
  when the item that shows them is made anew (rows of a `ListView` that scroll back into view).
- `let_go` (`lib.rs`, `opengl_surface.rs`, `cached_image.rs`): with the window put away beside the clock, `app/src/rest.rs` asks
  for everything back that can be made again: kept pictures, texts, shapes, and the textures nothing holds.
- `glass.rs` also paints two things for the profile screen: kind 5, the light on clear glass over a picture, and kind 6, a room full of slowly flowing colours.
  Kind 7 is the field for a PIN: a capsule that runs down into the keys of a phone, one liquid.
  Kind 8 is a soft shadow or glow, worked out point by point instead of painted into a picture for each size.
- `itemrenderer.rs`, `draw_image_impl`: pictures 600 across, drawn at less than half of that, are read from smaller copies.
- `glass.rs`, kinds 10 to 12, for Live TV: a picture that melts at a line or at its foot, the bubble of a switch, and two teams' colours that press against each other.
