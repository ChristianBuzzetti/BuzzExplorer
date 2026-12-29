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
ones untouched for months, the duplicates and the temporary ones, to pick and send to the Recycle Bin. One of each
set of duplicates always stays. What belongs to Windows or to a program is shown but can't be picked.

![The map of blocks on the Space page](docs/images/espacio.png)

### The wheel, when dragging with Shift

Drag files, press **Shift**, and a wheel opens around the pointer. Let go on a choice and it's done. Each press of
Shift turns to the next page:

- **Actions:** compress, copy the path, put on the shelf, properties, share, recycle.
- **Copy to** and **Move to:** your folders and favorites.
- **Convert**, for pictures: PNG, JPG, WebP, BMP, or half the size. The original is left alone.

Letting go in the middle, or Esc, cancels. There are 12 skins, in any color.

![The wheel of choices around a file being dragged](docs/images/rueda.png)

### The status strip, on top

The song playing, with its cover and controls; processor and memory; network, Bluetooth, brightness, volume, battery,
date and time, in groups, with all the free room of the bar. The mouse wheel over the volume or the brightness
changes them. In a narrow window it keeps what matters most.

### By the clock

The icon opens a menu of its own: a new window, search across the computer, your folders and favorites, what you
opened last, the free space on each drive and the app's pages. The arrow keys go through it.

### Tidying up, made easy

- **Downloads, by your rules:** each folder takes the types and extensions you give it (`.json, .xml, .csv`), and what
  has no rule is listed apart, to give it one with a click. You see what would move first, then move it yourself or let
  it happen every two minutes. Nothing is deleted or replaced, and every file can be put back.
- **Extract text:** copies all the text of a file: Word, Excel, PowerPoint, PDF, HTML, code, and also photos,
  screenshots and scanned PDFs, read by Windows on your PC. It is in the right-click menu and on the wheel.
- **Rename many:** one name for all, find and replace, numbers, the date or letter case, with the result in view as you
  type. Ctrl+Z undoes it.

### Tell it what to do

The microphone's panel, with your orb, understands phrases such as *open downloads*, *find photos*, *show preview*,
*next*, *go back*, or the name of a file in view. For now it only looks: nothing you say changes a file. There is no
voice model and no internet: Windows recognizes the phrases on your PC, and the microphone opens only when you press
the button.

### Yours

The **Studio** has six tabs:

- **Palette:** the theme and the accent, with a color square for any shade.
- **Logo:** its shape, its eyes and how it moves.
- **Boberto:** his clothes, his visor and what he does. Fold him away when he is in the way.
- **Wheel:** the 18 skins of the Shift wheel.
- **Orb:** 12 designs, with their colors, backdrop and pace.
- **Cursor:** the shape, size and color of the pointer inside the app.

![The Studio's Wheel tab, with its 18 skins](docs/images/estudio-rueda.png)

![The Studio's Orb tab](docs/images/estudio-orbe.png)

### And the everyday things

- Tabs, two panes side by side, and saved groups of tabs.
- A preview pane, and a quick look with the space bar: pictures, video, PDF, code, Markdown and
  HTML (the page or its code, without running scripts or going online), with zoom and up to the whole window.
- The wheel's button, held down, to go fast through a long folder.
- Archives that open like folders.
- Tags, favorites, a shelf to gather files from several places, and search across the computer.
- Its own context menu, in the order you like, with Windows' commands inside.
- SFTP and WebDAV servers, network shares and phones.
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
