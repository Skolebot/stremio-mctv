# Stremio TV for Android TV

The TV sibling of the app in this repository, made for a remote: Slint and Rust for everything you see,
Stremio's own `stremio-core` behind it, and Android's own player (Media3) for the films.

- `src`: the app. `src/android.rs` and `android/app/src/main/java/…/Tv.java` are the only parts that know Android.
- `ui`: the look. The glass is painted by `../vendor/i-slint-renderer-skia/glass.rs`, as on the PC.
- `cargo run --bin tv-window` opens it in a window with a pretended player (`SLINT_SCALE_FACTOR=2` for 1920 × 1080).
- `.github/workflows/shield.yml` builds the app file. It is signed with the key in this folder, which is
  public like Android's debug key: only install files you got from a build you trust.

It asks Stremio, the add-ons you have and images.metahub.space (wide pictures and titles), nothing else.
Not made by Stremio. GPL-3.0, like Stremio Native, which it is built on.
