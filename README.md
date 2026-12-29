<p align="center"><img src="crates/app/assets/brand/arke.svg" width="112" alt="Logo de BuzzExplorer"></p>

<h1 align="center">BuzzExplorer</h1>

<p align="center"><b>El explorador de archivos de la familia Buzz, para Windows.</b><br>
Rápido, con pestañas, y con todo a mano: el espacio del disco, la música, y lo que querés hacer con cada archivo.</p>

<p align="center"><b>Español</b> · <a href="README.en.md">English</a></p>

<p align="center"><img src="docs/images/inicio.png" alt="BuzzExplorer con una carpeta abierta, Boberto en la barra lateral y la barra de estado arriba"></p>

## Lo que tiene

### Ver qué te ocupa el disco

El botón **Espacio** mide una carpeta o un disco entero y lo dibuja como un mapa de bloques: cuanto más
grande el bloque, más ocupa. El mapa crece mientras cuenta. Un clic entra en la carpeta. Al lado, los archivos
más grandes, los que no tocás hace meses y los temporales, para elegir y mandar a la Papelera. Lo que es
de Windows o de un programa se muestra, pero no se puede elegir.

![El mapa de bloques de la página Espacio](docs/images/espacio.png)

### La rueda, al arrastrar con Shift

Arrastrá archivos, apretá **Shift** y aparece una rueda alrededor del cursor. Soltás sobre una opción y listo.
Cada toque de Shift pasa a la página siguiente:

- **Acciones:** comprimir, copiar la ruta, dejar en la bandeja, propiedades, compartir, papelera.
- **Copiar a** y **Mover a:** tus carpetas y tus favoritos.
- **Convertir**, si son imágenes: PNG, JPG, WebP, BMP, o la mitad de tamaño. El original no se toca.

Soltar en el centro o apretar Esc cancela. Tiene 12 aspectos para elegir y el color que quieras.

![La rueda de opciones alrededor de un archivo que se arrastra](docs/images/rueda.png)

### La barra de estado, arriba

La canción que suena, con su tapa y sus controles; procesador y memoria; red, Bluetooth, brillo, volumen, batería,
fecha y hora, en grupos y con todo el lugar libre de la barra. La rueda del mouse sobre el volumen o el brillo
los cambia. Cuando la ventana es angosta, se queda con lo más importante.

### Junto al reloj

El ícono abre un menú propio: ventana nueva, búsqueda en toda la PC, tus carpetas y favoritos, lo último que
abriste, el espacio libre de cada disco y las páginas de la app. Se recorre con las flechas.

### A tu manera

El **Estudio** tiene seis pestañas:

- **Paleta:** el tema y el acento, con un cuadrado de color para cualquier tono.
- **Logo:** su forma, sus ojos y cómo se mueve.
- **Boberto:** su ropa, su visor y lo que hace. Se lo puede plegar cuando molesta.
- **Rueda:** los 12 aspectos de la rueda de Shift.
- **Orbe:** 12 diseños, con sus colores, su fondo y su ritmo.
- **Cursor:** la forma, el tamaño y el color del puntero dentro de la app.

![La pestaña Rueda del Estudio, con sus 12 aspectos](docs/images/estudio-rueda.png)

![La pestaña Orbe del Estudio](docs/images/estudio-orbe.png)

### Y lo de todos los días

- Pestañas, dos paneles lado a lado y grupos de pestañas guardados.
- Vista previa y vistazo rápido con la barra espaciadora: imágenes, video, PDF, código y Markdown.
- Comprimidos que se abren como carpetas.
- Etiquetas, favoritos, bandeja para juntar archivos de varios lados y búsqueda en toda la PC.
- Menú contextual propio que se puede ordenar, y los comandos de Windows adentro.
- Servidores SFTP y WebDAV, recursos de red y celulares.
- 17 idiomas, y todo se puede manejar con el teclado.

La lista completa está en [docs/features.md](docs/features.md) y los atajos en [docs/keyboard.md](docs/keyboard.md)
(en inglés).

**En camino:** pedirle cosas por voz, con un modelo que corra en la PC. Hoy está solo el panel con la orbe: todavía
no escucha ni usa el micrófono.

## Bajarlo

Las versiones se publican en [Releases](https://github.com/ChristianBuzzetti/BuzzExplorer/releases). Hace falta
Windows 10 versión 1809 o posterior. El programa no está firmado con un certificado, así que SmartScreen puede
avisar la primera vez.

Al cerrar la última ventana la app sigue junto al reloj; para cerrarla del todo, clic derecho en el ícono y
**Salir de BuzzExplorer**.

## Compilarlo

Con [Rust](https://rustup.rs) y las herramientas de C++ de Visual Studio:

```sh
cargo run -p arke-app          # para desarrollar
cargo xtask build stable       # el exe y el instalador, en dist/ (el instalador pide Inno Setup 6.7.4)
```

Si el enlazador falla con `LNK1104`, la ruta es muy larga: cloná en una carpeta más corta o definí
`CARGO_TARGET_DIR`.

| Carpeta | Qué hay |
|---|---|
| `crates/app` | La aplicación: ventanas, páginas, menús y textos |
| `crates/ui` | Tema, íconos y controles |
| `crates/platform` | Lo que se le pide a Windows |
| `crates/core` | Lectura de carpetas, búsqueda y medición de espacio |
| `docs` | Guías |

## Licencia y origen

BuzzExplorer es una versión modificada de [Arke](https://github.com/Koimsurai/Arke), de Koimsurai, desde el 28 de
diciembre de 2026. No es un proyecto oficial de Arke ni tiene su respaldo.

Se distribuye con la [AGPL-3.0](LICENSE) y los términos adicionales de [NOTICE](NOTICE). Los avisos de terceros están
en [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) y [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

Copyright © 2026 Koimsurai · Cambios: Copyright © 2026 Christian Buzzetti
