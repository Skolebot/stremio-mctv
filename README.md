<div align="center">

# Stremio TV

**Stremio on Windows, made to look and feel like the TV app on a Mac.**

[Download](#download) · [What's in it](#whats-in-it) · [Questions](#questions) · [Build it yourself](#build-it-yourself)

<img src=".github/pictures/home.webp" width="900" alt="The Home page: a large banner, a glass sidebar and Continue Watching">

</div>

Your Stremio account, library and add-ons, in a calm window with a glass sidebar, a big banner and a player that stays out of the way. It's a real program written in Rust, not a website in a window.

It installs beside the normal Stremio and keeps its own data, so you can try it without losing anything.

## What's in it

<table>
<tr>
<td width="50%"><img src=".github/pictures/movie.webp" alt="A movie's page"><br><b>Pages with room for the picture.</b> Play, trailer, cast and related titles. The arrow beside Play lets you pick the source.</td>
<td width="50%"><img src=".github/pictures/series.webp" alt="A series' page with its episodes in a row"><br><b>Episodes in a row.</b> See what you've watched and carry on where you stopped.</td>
</tr>
<tr>
<td><img src=".github/pictures/library.webp" alt="The Library, with a preview over one of the posters"><br><b>Library with previews.</b> Rest the pointer on a poster to see its trailer.</td>
<td><img src=".github/pictures/calendar.webp" alt="The Calendar"><br><b>Calendar.</b> When the next episodes of your shows come out.</td>
</tr>
</table>

### The player

<img src=".github/pictures/player.webp" width="900" alt="The player, with the movie's colours glowing in the black bars">

- **Light around the movie:** its colours glow softly into the black bars. Off, Soft or Bright.
- **Sharper picture:** Anime4K for anime and FSR for everything else.
- **Hold the mouse button** on the movie to play it at 1.5x.
- **Small window** that stays on top, in the movie's own shape.
- **Skip Intro** and **Up Next**, with the next episode ready before this one ends.
- **Discord** can show what you're watching. You can turn it off.

<sub>The movies and shows in these pictures are made up. The pictures are drawn from the app's own interface.</sub>

## Download

There's no finished release yet. Every change is built automatically, and you can download the newest build:

1. Sign in to GitHub. (GitHub only lets signed-in people download builds.)
2. Open the [list of finished builds](https://github.com/Skolebot/stremio-mctv/actions/workflows/release.yml?query=branch%3Aapple-tv+is%3Asuccess) and click the top one.
3. Scroll to the bottom and download **Stremio-TV-setup**.
4. Unzip it and run the installer. Windows may warn about it, because the installer isn't signed: **More info** > **Run anyway**.

**You need** Windows 11, a processor with AVX2 (most from 2013 or later) and a graphics card with OpenGL 3.3.

## Questions

**Do I need a Stremio account?**
No, you can go in as a guest. Sign in to get your library and add-ons, the same ones as in the normal Stremio.

**Does it come with movies and shows?**
No. Like Stremio, it only shows what your own add-ons find.

**Does it update by itself?**
No. Download a newer build and install it over the old one. Your settings stay.

**How do I remove it?**
Like any other program, in Windows' Settings under Apps.

**Something is broken?**
It's a hobby project and still changes a lot, so that can happen. Please don't report it to the original project if it's something that only happens here.

## Build it yourself

The code is on the [`apple-tv`](https://github.com/Skolebot/stremio-mctv/tree/apple-tv) branch. It builds the same way as the original: follow [its instructions](https://github.com/stremio-native/stremio-native#%EF%B8%8F-building-from-source), but clone this one:

```bash
git clone --branch apple-tv https://github.com/Skolebot/stremio-mctv.git
```

## Thanks

Stremio TV is a changed version of **[Stremio Native](https://github.com/stremio-native/stremio-native)** by perpetus and contributors, changed since December 2026. They made the engine under it: the streaming, the player, add-ons, profiles and downloads. If you like this, give theirs a star too.

It also stands on [Slint](https://slint.dev), [mpv](https://mpv.io), [Anime4K](https://github.com/bloc97/Anime4K), AMD FSR and [ThumbFast](https://github.com/po5/thumbfast) (MPL-2.0, see [`licenses/thumbfast`](licenses/thumbfast/NOTICE.md)).

Licence: [GPL-3.0](LICENSE). Not made by or connected to Stremio or Apple.
