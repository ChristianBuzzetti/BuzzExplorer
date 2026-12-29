<p align="center"><img src="crates/app/assets/brand/arke.svg" width="96" alt="Logo de BuzzExplorer"></p>

<h1 align="center">BuzzExplorer</h1>

<p align="center"><b>Un explorador de archivos rápido para Windows, con la identidad Buzz.</b><br>
Dibujado por GPU, escrito en Rust, un solo exe.</p>

<p align="center"><a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a> · <a href="README.ja.md">日本語</a> · <a href="README.de.md">Deutsch</a> · <b>Español</b> · <a href="README.pt-BR.md">Português (Brasil)</a> · <a href="README.ru.md">Русский</a> · <a href="README.fr.md">Français</a> · <a href="README.ko.md">한국어</a></p>

BuzzExplorer es una **versión modificada de [Arke](https://github.com/Koimsurai/Arke)**, de Koimsurai,
con cambios desde el 28 de diciembre de 2026. No es un proyecto oficial de Arke ni lo respalda o mantiene
su autor.

## Qué cambia respecto de Arke

- Nombre, logo e identificadores propios: se instala al lado de Arke sin pisarlo (carpetas, instalador,
  servicio de búsqueda y registro separados).
- Las actualizaciones se buscan en este repositorio y se verifican con una clave propia.
- Las paletas y los acentos de BuzzAgent: 18 temas oscuros y 7 claros, además del gris y el negro puro
  de Arke (Configuración › Apariencia).

## Descargar

En [Releases](https://github.com/ChristianBuzzetti/BuzzExplorer/releases). Requiere Windows 10 1809 o
posterior. Los exe no llevan firma de código, así que SmartScreen puede avisar la primera vez. Para Linux
no se publican paquetes.

## Compilar

Con [Rust](https://rustup.rs) y las Build Tools de Visual Studio (C++):

```sh
cargo run -p arke-app          # desarrollo
cargo xtask build stable       # exe e instalador en dist/ (el instalador necesita Inno Setup 6.7.4)
```

Si el enlazador falla con `LNK1104`, la ruta es demasiado larga: cloná en una carpeta más corta o definí
`CARGO_TARGET_DIR`.

La documentación de [`docs/`](docs/README.md) y los README en idiomas distintos del español y el inglés vienen
de Arke y usan ese nombre. Por dentro, los crates y los archivos también lo conservan.

## Licencia

[AGPL-3.0](LICENSE), con los términos adicionales de [NOTICE](NOTICE). Avisos de terceros en
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) y [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
"Arke" y su logo son de Koimsurai: ver [TRADEMARK.md](TRADEMARK.md).

Copyright © 2026 Koimsurai ([NOTICE](NOTICE))
