# A home screen for Android TV

Looks and moves like tvOS, drawn by `../tvkit` in Rust: a dock of glass, a grid of apps, what apps recommend above the dock,
Control Center, open apps, moving and hiding. `android/…/Home.java` asks Android for what is needed, `Button.java` is the
optional service behind the Home button.

- It reads which apps are installed, and Android's own lists of recommendations if that is allowed. It fetches the pictures
  those lists name. It sends nothing anywhere.
- The service sees which app comes to the front and the Home button. It can't read what is written or shown in apps. When an app
  is left with the Home button, a small picture of the screen is kept in memory for the open apps.
- `cargo run --bin home-try FOLDER < steps` runs it without a television, with invented apps.
- Signed with the key in this folder, which is public like Android's debug key: only install files from a build you trust.

GPL-3.0.
