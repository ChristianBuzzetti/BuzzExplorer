# Subir BuzzExplorer a Microsoft Store

## Antes de empezar

1. En [Partner Center](https://partner.microsoft.com/dashboard) creá un producto nuevo de tipo
   **Aplicación MSIX o PWA** y reservá el nombre `BuzzExplorer`.
2. En **Administración del producto > Identidad del producto** comprobá que diga lo mismo que
   `packaging/store/build.ps1`:
   - `Package/Identity/Name`: `ChristianBuzzetti.BuzzExplorer`
   - `Package/Identity/Publisher`: `CN=C05D5263-64BD-4C16-8076-636025C1D4E3`
   - `PublisherDisplayName`: `ChristianBuzzetti`

   Si el primero sale distinto, volvé a armar el paquete con `-Name`, porque la tienda lo rechaza.
   No hace falta firmarlo: lo firma la tienda.

## Qué va en cada parte del envío

| Sección | Qué poner |
| --- | --- |
| Paquetes | `BuzzExplorer_<versión>_x64.msix` |
| Precio y disponibilidad | Gratis, todos los mercados |
| Propiedades > Categoría | Utilidades y herramientas > Administradores de archivos |
| Propiedades > Sitio web | `https://github.com/ChristianBuzzetti/BuzzExplorer` |
| Propiedades > Directiva de privacidad | `https://github.com/ChristianBuzzetti/BuzzExplorer/blob/main/packaging/store/ficha/privacidad.md` |
| Clasificación por edades | Cuestionario IARC: ninguna respuesta afirmativa de contenido |
| Listado en español | `listado-es.md` |
| Listado en inglés | `listado-en.md` |
| Capturas | `docs/images/inicio.png`, `espacio.png`, `estudio.png` y `rueda-completa.png` (mínimo 1366 x 768) |
| Logotipos de la tienda | `icono-300.png` (300 x 300), `caja-1080.png` (1:1), `poster-720x1080.png` (2:3) |

## Justificación de `runFullTrust`

Partner Center la pide porque la aplicación es de escritorio. Texto para pegar:

> BuzzExplorer is a Win32 desktop file manager. It needs full trust to browse, copy, move, rename
> and delete the files the user chooses anywhere on their disks, to show the Windows context menu
> for them, and to read system status (battery, volume, network) for its status strip.

## Notas para la certificación

> No account or sign-in is needed. Open the app and browse any folder. Hold Shift while dragging a
> file to open the action wheel. The disk space map is the second button at the bottom left. The app
> stays in the notification area after its window is closed; right-click its icon to quit.

## Licencia

El código es AGPL-3.0: el enlace al repositorio con el código tiene que figurar en la ficha.
