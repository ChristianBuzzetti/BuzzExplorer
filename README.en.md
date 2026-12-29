<p align="center"><img src="crates/app/assets/brand/arke.svg" width="112" alt="BuzzExplorer logo"></p>

<h1 align="center">BuzzExplorer</h1>

<p align="center"><b>The Buzz family's file explorer for Windows.</b><br>
Fast, with tabs, and with everything at hand: your disk space, your music, and what you want to do with each file.</p>

<p align="center"><a href="README.md">Español</a> · <b>English</b></p>

<p align="center"><img src="docs/images/inicio.png" alt="BuzzExplorer with a folder open, Boberto in the sidebar and the status strip on top"></p>

## What it has

### See what fills your disk

The **Space** button measures a folder or a whole drive and draws it as a map of blocks: the larger the block, the
more it takes. The map grows while it counts, and a click goes into a folder. Beside it are the largest files, the
ones untouched for months and the temporary ones, to pick and send to the Recycle Bin. What belongs to Windows or
to a program is shown but can't be picked.

![The map of blocks on the Space page](docs/images/espacio.png)

### The wheel, when dragging with Shift

Drag files, press **Shift**, and a wheel opens around the pointer. Let go on a choice and it's done. Each press of
Shift turns to the next page:

- **Actions:** compress, copy the path, put on the shelf, properties, share, recycle.
- **Copy to** and **Move to:** your folders and favorites.
- **Convert**, for pictures: PNG, JPG, WebP, BMP, or half the size. The original is left alone.

Letting go in the middle, or Esc, cancels.

![The wheel of choices around a file being dragged](docs/images/rueda.png)

### The status strip, on top

The song playing, with its cover and controls; processor and memory; network, Bluetooth, brightness, volume, battery,
date and time. The mouse wheel over the volume or the brightness changes them. In a narrow window it keeps what
matters most.

### Yours

The **Studio** has the palette and accent (with a color square for any shade), the logo's shape and gestures, and
**Boberto**: his clothes, his visor and what he does. Fold him away when he is in the way.

![The Studio, with the shapes of the logo](docs/images/estudio.png)

### And the everyday things

- Tabs, two panes side by side, and saved groups of tabs.
- A preview pane, and a quick look with the space bar: pictures, video, PDF, code and Markdown.
- Archives that open like folders.
- Tags, favorites, a shelf to gather files from several places, and search across the computer.
- Its own context menu, in the order you like, with Windows' commands inside.
- SFTP and WebDAV servers, network shares and phones.
- An icon by the clock, with your folders, favorites and the app's pages one click away.
- 17 languages, and everything can be done from the keyboard.

The whole list is in [docs/features.md](docs/features.md), the shortcuts in [docs/keyboard.md](docs/keyboard.md).

## Download

Versions are published in [Releases](https://github.com/ChristianBuzzetti/BuzzExplorer/releases). It needs Windows 10
version 1809 or later. The program isn't signed with a certificate, so SmartScreen may warn the first time.

After the last window closes, the app stays by the clock; to close it, right-click the icon and choose
**Quit BuzzExplorer**.

## Build

With [Rust](https://rustup.rs) and the Visual Studio Build Tools (C++):

```sh
cargo run -p arke-app          # development
cargo xtask build stable       # exe and installer in dist/ (the installer needs Inno Setup 6.7.4)
```

If the linker fails with `LNK1104`, the path is too long: clone into a shorter folder or set `CARGO_TARGET_DIR`.

## License and origin

BuzzExplorer is a modified version of [Arke](https://github.com/Koimsurai/Arke) by Koimsurai, changed since
28 December 2026. It is not an official Arke project, nor endorsed by its author.

It is distributed under the [AGPL-3.0](LICENSE) with the additional terms in [NOTICE](NOTICE). Third-party notices are
in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

Copyright © 2026 Koimsurai · Changes: Copyright © 2026 Christian Buzzetti
