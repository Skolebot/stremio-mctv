Stremio TV for the NVIDIA Shield (and other Android TV boxes with Android 9 or newer), made for the remote. **[Watch the video](https://github.com/Skolebot/stremio-mctv/releases/download/shield-v1.5.3/Stremio-TV-Shield-video.mp4)** (its movies are free films by the Blender Foundation, CC BY). **This is not the Windows version**: that one is [here](https://github.com/Skolebot/stremio-mctv/releases/latest).

### Install it

1. On the Shield, download `Stremio-TV-Shield.apk` below. An app like **Downloader** or **Send files to TV** makes that easy.
2. Open the file and allow the app you opened it with to install apps, if the Shield asks.

It goes over an older version of this app, and your settings stay. It installs beside the normal Stremio.

### New in 1.5.3

(The version before was 0.3.0. From now on the number is the same as on the PC.)

**A new design for every page.** Larger pictures, calmer pages and movement the way a television should have it. One page goes out of focus while the next comes into it.

**Home**
- **There at once:** Home opens with the rows of the last time and brings them up to date behind it.
- **Continue Watching** says when new episodes are out, and **Upcoming Episodes** shows what comes in the next days of the shows in your library.
- **Your Friends Liked**: link Trakt or Letterboxd and see what your friends rated, with their stars and their Letterboxd reviews on the title's page.
- Trailers play behind the big picture. The top ten have their numbers, and genres have a page each.
- Put the rows in your own order, or hide them. It's saved in your Stremio account, so the PC app shows the same.
- What you're watching is in Android's own **Play Next** row too, and goes on from there.

**The player**
- A timeline of glass with pictures out of the film, chapters with pictures, and **Skip Intro**.
- Below it: episodes, who plays in it, and what else you're watching.
- **The next episode** starts by itself, and after three it asks whether you're still watching.
- **Skip back and subtitles show** until you're back where you were, for the line you missed.
- Enhance Dialogue, Reduce Loud Sounds, speed, a sleep timer, and a second subtitle language.
- When a source is slow or can't be shown, the next one takes over. When the internet goes away, the film waits and goes on by itself.

**More**
- **Live TV** with what's on now, sports first, and a guide.
- **Search** with suggestions, by voice, and a page for every actor.
- **Playlists**, filler marks for anime, and Hide Spoilers.
- The remote's play button plays whatever you're on. Controllers work too.

### Good to know

- This is an early version. It was tried on an Android TV emulator and with made-up films, **not yet on a real Shield**. If it stutters, turn off **Liquid Glass** in Settings > Appearance.
- It comes without films and series: like Stremio, it only shows what your own add-ons find. It plays direct links, not torrents.
- What it asks on the internet, besides Stremio and your add-ons: GitHub for new versions, TheIntroDB for intros, Trakt and Letterboxd if you link them, Wikipedia for photos of the cast, AnimeFillerList for filler episodes, and YouTube for trailers. Each has a switch in Settings.

`SHA256SUMS.txt` lets you check that the download is complete. Only install files from this page: the signing key is public, like Android's own test key.

Built on [Stremio Native](https://github.com/stremio-native/stremio-native) by perpetus and contributors. Licence: GPL-3.0; the source is attached below. Not made by or connected to Stremio, NVIDIA or Apple.
