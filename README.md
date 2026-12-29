<div align="center">

# Stremio TV

**Stremio on Windows, made to look and feel like the TV app on a Mac.**

[Download](#download) · [What's in it](#whats-in-it) · [NVIDIA Shield](#nvidia-shield) · [Questions](#questions) · [Build it yourself](#build-it-yourself)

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
<td><img src=".github/pictures/friends.webp" alt="Home, with the row From Your Friends: posters with a friend's name and stars below"><br><b>From Your Friends.</b> What they liked, with their stars, and what they wrote on the movie's page.</td>
</tr>
</table>

### Your Stremio profiles

<img src=".github/pictures/profiles.webp" width="900" alt="Who's Watching? with a picture of glass for each profile">

<img src=".github/pictures/pin.webp" width="900" alt="A PIN, typed on a keypad of glass">

The profiles of your Stremio account (a part of Stremio Supporter), the same as in Stremio's own apps, each with its own add-ons, library and history. Click the PIN field or pull it down and it runs out into a keypad; typing works too. Hold a profile to edit it, as on an iPhone. Without Supporter you can make profiles that stay on your PC.

### Live TV

<img src=".github/pictures/live.webp" width="900" alt="Live TV: a large banner, what is on now, and sports">

Sports are there with every add-on. The Watch page and the guide need one with channels and a programme guide.

<table>
<tr>
<td width="50%"><img src=".github/pictures/live-guide.webp" alt="The guide: a row for each channel, with a red line at the current time"><br><b>The guide.</b> What's on shows its picture and glows where the red line crosses it.</td>
<td width="50%"><img src=".github/pictures/live-sports.webp" alt="The Sports page: a match with its score, teams to follow, and the matches to come"><br><b>Sports.</b> The NBA, the Superliga, the Premier League and more, with live scores. Follow your teams and get a reminder before they play.</td>
</tr>
<tr>
<td><img src=".github/pictures/live-four.webp" alt="Four channels at once"><br><b>Up to four channels at once.</b> Press V to add one, and Left or Right to choose which one you hear.</td>
<td><br><b>While you watch:</b> Up and Down change the channel, Backspace goes back to the last one, and G opens a small guide. Leave the player and the channel plays on in the corner.</td>
</tr>
</table>

<sub>The channels, programmes and matches in these pictures are made up. Live scores are powered by [SportScore](https://sportscore.com/).</sub>

### More to find

- **From Your Friends:** link Letterboxd or Trakt. The other profiles on your account count as friends too.
- **Calendar:** when the next episodes of your shows come out.
- **Playlists**, Surprise Me, and people in the search.
- **Home your way:** move, rename and hide its rows.
- **Offline Mode** and whole seasons downloaded with one button.
- **Filler episodes** of anime have a small mark.
- **Controllers** work, if you turn them on in Settings.

### The player

<img src=".github/pictures/player.webp" width="900" alt="The player, with the movie's colours glowing in the black bars">

- **Light around the movie:** its colours glow softly into the black bars. Off, Soft or Bright.
- **Sharper picture:** Anime4K for anime and FSR for everything else.
- **Hold the mouse button** on the movie to play it at 1.5x.
- **Small window** that stays on top, in the movie's own shape.
- **A timeline of glass:** the knob turns clear while you hold it.
- **Louder Voices and Night Mode**, chapters with pictures, and a pause screen.
- **Skip Intro** and **Up Next**, with the next episode ready before this one ends.
- **Discord** can show what you're watching. You can turn it off.

<sub>The movies in these pictures are the free films of [Blender Studio](https://studio.blender.org/films/), (CC) Blender Foundation; the posters were made for this page from frames of them ([credits](.github/pictures/CREDITS.md)). The cats are Stremio's own profile pictures, and the friends are made up.</sub>

## Download

1. **[Download Stremio TV for Windows](https://github.com/Skolebot/stremio-mctv/releases/latest/download/Stremio-TV-Windows.exe)**, or see [what's new](https://github.com/Skolebot/stremio-mctv/releases/latest).
2. Run it. Windows may warn about it, because the installer isn't signed: **More info** > **Run anyway**.

**You need** Windows 11, a processor with AVX2 (most from 2013 or later) and a graphics card with OpenGL 3.3.

## NVIDIA Shield

<a href="https://github.com/Skolebot/stremio-mctv/releases/download/shield-v1.5.3/Stremio-TV-Shield-video.mp4"><img src=".github/pictures/shield.webp" width="900" alt="Home on the television: a large picture, Play, and Continue Watching"></a>

The same look for the television, made for the remote. **[Watch the video](https://github.com/Skolebot/stremio-mctv/releases/download/shield-v1.5.3/Stremio-TV-Shield-video.mp4)**, or **[download it](https://github.com/Skolebot/stremio-mctv/releases/tag/shield-v1.5.3)** and see how to install it.

<table>
<tr>
<td width="50%"><img src=".github/pictures/shield-film.webp" alt="A movie's page with the friends' reviews"><br><b>Your friends' stars and reviews</b> on a movie's page.</td>
<td width="50%"><img src=".github/pictures/shield-player.webp" alt="The player with its chapters open"><br><b>A player like Apple's,</b> with chapters, episodes, Skip Intro and the next episode by itself.</td>
</tr>
<tr>
<td><img src=".github/pictures/shield-live.webp" alt="Live TV: what is on now"><br><b>Live TV</b> with a guide, for add-ons with channels.</td>
<td><img src=".github/pictures/shield-who.webp" alt="Who's Watching? with a cat for each profile"><br><b>Your Stremio profiles,</b> with their PINs.</td>
</tr>
</table>

It's an early version for Android 9 or newer, tried on an emulator and not yet on a real Shield. The code is on the [`shield`](https://github.com/Skolebot/stremio-mctv/tree/shield) branch.

## Questions

**Do I need a Stremio account?**
No, you can go in as a guest. Sign in to get your library and add-ons, the same ones as in the normal Stremio.

**Does it come with movies and shows?**
No. Like Stremio, it only shows what your own add-ons find.

**Does it update by itself?**
Yes, from version 1.4.1 on. A row in the sidebar shows a new version; press **Restart**, or just close the app and it goes in by itself. Older versions need 1.4.1 installed by hand once. The app asks GitHub for this; you can turn it off in Settings > General.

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
