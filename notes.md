Stremio TV for the NVIDIA Shield (and other Android TV boxes with Android 9 or newer), made for the remote. **This is not the Windows version**: that one is [here](https://github.com/Skolebot/stremio-mctv/releases/latest).

**[Watch the video](https://github.com/Skolebot/stremio-mctv/releases/download/shield-v0.3.0/Stremio-TV-Shield-video.mp4)**

### Install it

1. On the Shield, download `Stremio-TV-Shield.apk` below. An app like **Downloader** or **Send files to TV** makes that easy.
2. Open the file and allow the app you opened it with to install apps, if the Shield asks.

It goes over an older version of this app, and your settings stay. It installs beside the normal Stremio.

### New in 0.3.0

- **"Who's Watching?"** The profiles of your Stremio account, with their own add-ons, library and history. The pictures grow under the remote and light up the room in their own colours.
- **PINs on a keypad of glass**, as on an iPhone.
- **Hold OK on a profile to edit it:** name, picture and PIN. (In the main profile.)
- **Switch profile** at the top of the sidebar.
- **An intro** when the app starts. Any button skips it.
- **News of new versions.** They're fetched by themselves and wait in the sidebar; Android asks before anything is installed. To find them the app asks GitHub after it starts and every six hours. Off: Settings > Look for New Versions.

### Good to know

- This is an early version. It was tried on an Android TV emulator and with a stand-in for Stremio's profile service, not yet on a real Shield. If it stutters, turn off **Liquid Glass** in the settings.
- It comes without films and series: like Stremio, it only shows what your own add-ons find. It plays direct links, not torrents.
- The films and the people in the video are made up.

`SHA256SUMS.txt` lets you check that the download is complete. Only install files from this page: the signing key is public, like Android's own test key.

Built on [Stremio Native](https://github.com/stremio-native/stremio-native) by perpetus and contributors. Licence: GPL-3.0; the source is attached below. Not made by or connected to Stremio, NVIDIA or Apple.
