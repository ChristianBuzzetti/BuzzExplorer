<p align="center"><img src="crates/app/assets/brand/arke.svg" width="96" alt="BuzzExplorer logo"></p>

<h1 align="center">BuzzExplorer</h1>

<p align="center"><b>A fast file explorer for Windows, with the Buzz identity.</b><br>
GPU-rendered, written in Rust, one exe.</p>

<p align="center"><b>English</b> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a> · <a href="README.ja.md">日本語</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <a href="README.pt-BR.md">Português (Brasil)</a> · <a href="README.ru.md">Русский</a> · <a href="README.fr.md">Français</a> · <a href="README.ko.md">한국어</a></p>

BuzzExplorer is a **modified version of [Arke](https://github.com/Koimsurai/Arke)** by Koimsurai, changed
since 28 December 2026. It is not an official Arke project, nor endorsed or supported by its author.

## What differs from Arke

- Its own name, logo and identifiers: it installs beside Arke without touching it (separate folders,
  installer, search service and registry keys).
- Updates come from this repository and are checked against its own key.
- BuzzAgent's palettes and accents: 18 dark themes and 7 light ones, besides Arke's gray and pure black
  (Settings › Appearance).

## Download

From [Releases](https://github.com/ChristianBuzzetti/BuzzExplorer/releases). Needs Windows 10 version 1809
or later. The exes aren't code-signed, so SmartScreen may warn the first time. No Linux packages are
published.

## Build

With [Rust](https://rustup.rs) and the Visual Studio Build Tools (C++):

```sh
cargo run -p arke-app          # development
cargo xtask build stable       # exe and installer in dist/ (the installer needs Inno Setup 6.7.4)
```

If the linker fails with `LNK1104`, the path is too long: clone into a shorter folder or set
`CARGO_TARGET_DIR`.

The guides in [`docs/`](docs/README.md) and the READMEs in languages other than English and Spanish come
from Arke and use its name. Crates and files inside keep it too.

## License

[AGPL-3.0](LICENSE), with the additional terms in [NOTICE](NOTICE). Third-party notices are in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
"Arke" and its logo belong to Koimsurai: see [TRADEMARK.md](TRADEMARK.md).

Copyright © 2026 Koimsurai ([NOTICE](NOTICE))
