# Stremio TV for Android TV

The TV sibling of the app in this repository, made for a remote: Rust for everything you see (`../tvkit`),
Stremio's own `stremio-core` behind it, and Android's own player (Media3) for the films.

- `src`: the app. `src/android.rs` and `android/app/src/main/java/…/Tv.java` are the only parts that know Android.
- `src/draw.rs`: the look. The drawing itself, the glass and the motion are in `../tvkit`.
- `cargo run --bin tv-try FOLDER < steps` runs it without a screen and a pretended player, and saves pictures.
- `.github/workflows/shield.yml` builds the app file. It is signed with the key in this folder, which is
  public like Android's debug key: only install files you got from a build you trust.

It asks Stremio, the add-ons you have, images.metahub.space (wide pictures and titles), Gravatar if a profile has
its picture there, and GitHub for a newer version (off in the settings: "Look for New Versions").
Not made by Stremio. GPL-3.0, like Stremio Native, which it is built on.
