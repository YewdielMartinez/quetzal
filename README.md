# Quetzal

Quetzal es una app de notas local para Windows, hecha en Rust con GPUI. Forma parte del ecosistema
junto con Selachi (agentes de programación) y Dronte (gestor de bases de datos).

Todo se guarda como archivos en carpetas que tú eliges. No hay cuenta ni servicio en la nube.

## Funciones principales

- **Notas Markdown.** Las notas son archivos `.md` y `.txt` dentro de una bóveda. Tienen editor,
  vista previa, búsqueda, plantillas y etiquetas (`#etiqueta`).
- **Enlaces.** Se enlaza con `[[nota]]`. Cada nota muestra qué la enlaza (backlinks).
- **Grafo.** Muestra las notas y sus enlaces, en vista global o local.
- **Tareas.** Tableros tipo kanban por proyecto, vista de lista y "Mis tareas". Las tareas son
  archivos Markdown con front-matter.
- **Planes.** Documentos de planificación con estado de revisión. Un plan se puede dividir en tareas.
  Solo tú apruebas un plan.
- **Pizarras.** Archivos `.excalidraw` con formas, flechas que se pegan a las figuras, trazo a mano,
  texto, panel de propiedades, capas, alinear y guías inteligentes. Copiar y pegar usa el formato de
  Excalidraw. Estilos Limpio y A mano.
  - Imágenes PNG, JPEG, GIF (primer cuadro) y WebP de hasta 10 MB: pegar, soltar o insertar (`9`).
  - Exportar a PNG (1x, 2x, 3x) o SVG, toda la pizarra o la selección, y copiar como imagen. Se
    exporta con los colores claros.
  - Importar `.excalidraw`, PNG y SVG con la pizarra dentro, y la carpeta de una exportación de
    Kayro1 ya descomprimida. Siempre crea pizarras nuevas.
  - `![[Pizarra]]` o `![[Pizarra|400]]` en una nota la dibuja en Vista y Dividida.
- **Agentes.** `quetzal --mcp` expone la bóveda y los proyectos a agentes de código por MCP.
  Ver [docs/agentes.md](docs/agentes.md).
- **Enlaces entre apps.** Enlaces `quetzal://`, `selachi://` y `dronte://` (crate `eco_link`).
  El instalador de Quetzal registra solo `quetzal://`.

## Dónde están los datos

| Qué | Ruta por defecto | Cómo cambiarla |
|---|---|---|
| Ajustes | `%APPDATA%\Quetzal` | `--data-dir <ruta>` |
| Bóveda (notas, tareas personales, planes, pizarras) | `Documentos\Quetzal` | `--vault <ruta>` o Ajustes |
| Tareas personales | `<bóveda>\Tareas` | |
| Planes personales | `<bóveda>\Planes` | |
| Pizarras personales | `<bóveda>\Pizarras` | |
| Datos de un proyecto | `<proyecto>\.selachi\` | |
| Tareas de un proyecto | `<proyecto>\.selachi\notes\tareas` | |
| Planes de un proyecto | `<proyecto>\.selachi\notes\planes` | |
| Pizarras de un proyecto | `<proyecto>\.selachi\notes\pizarras` | |

Además, la app monta en modo lectura otras carpetas:

- Las carpetas que añadas en Ajustes.
- Los documentos de cada proyecto: `README.md`, `docs\`, `CLAUDE.md` y `AGENTS.md`. Se quedan en el
  repositorio y no se copian.
- Las notas de Selachi y de Dronte. Con `--no-auto-mount` no se montan.

La app crea la carpeta de ajustes y la bóveda al arrancar. El desinstalador conserva la bóveda.

## Compilar, ejecutar y probar

Requisitos: Windows, la cadena de herramientas de Rust (`cargo`) y el repositorio `eco` en la
carpeta hermana (`..\eco`). Las rutas de los crates del ecosistema son relativas a esa carpeta.

Las dependencias `mk_*` y `gpui` vienen de GitHub, según `Cargo.toml`. El archivo
`..\.cargo\config.toml` (no versionado) puede apuntarlas a una copia local de motion-kit-gpui.

```powershell
cargo build --release -p quetzal_app          # genera target\release\quetzal.exe
cargo run -p quetzal_app                      # abre la app
cargo run -p quetzal_app -- --vault "<ruta de la bóveda>" --data-dir "<carpeta de ajustes>"
cargo run -p quetzal_app -- --help            # opciones
cargo test --workspace                        # pruebas de todos los crates de Quetzal
```

Opciones de `quetzal`:

- `--data-dir <ruta>`: carpeta de ajustes.
- `--vault <ruta>`: bóveda.
- `--no-auto-mount`: no montar las notas de Selachi ni de Dronte.
- `--mcp`: servidor MCP por stdio, sin ventana.
- `quetzal://…`: abre una nota o una búsqueda.
- `--help`, `--version`.

## Instalador

El instalador es de Inno Setup 6 y se instala solo para el usuario, sin administrador.

```powershell
.\packaging\installer\build.ps1                        # cargo build --release, stage e ISCC
.\packaging\installer\build.ps1 -SkipBuild             # empaqueta target\release\quetzal.exe existente
.\packaging\installer\build.ps1 -Version 0.0.1         # fija la versión
.\packaging\installer\build.ps1 -IsccPath "<ruta a ISCC.exe>"
.\packaging\installer\build.ps1 -SignCommand "<comando de firma sin el archivo>"
```

- Busca `ISCC.exe` en `$env:ISCC`, en el `PATH` y en las carpetas de Inno Setup 6 o 7. También
  acepta `-IsccPath`.
- Salida: `packaging\installer\dist\Quetzal-Setup-<versión>.exe` y `dist\SHA256SUMS.txt`.
- Sin `-SignCommand` no firma nada. Windows SmartScreen avisará en la primera ejecución.
- El instalador copia `quetzal.exe` a `%LOCALAPPDATA%\Programs\Quetzal`, crea los accesos del menú
  Inicio y registra `quetzal://` para el usuario. El escritorio y el `PATH` son tareas opcionales.
- Instalación silenciosa: `Quetzal-Setup-<versión>.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /CURRENTUSER`.

## Mapa de crates

| Crate | Función |
|---|---|
| `quetzal_app` | Aplicación de escritorio en GPUI. Produce el binario `quetzal`. |
| `quetzal_vault` | Índice en memoria de la bóveda y de las carpetas montadas. Sin GPUI. |
| `quetzal_graph` | Modelo del grafo y layout de fuerzas. Sin GPUI. |
| `quetzal_mcp` | Servidor MCP por stdio para agentes: tareas, planes, pizarras y notas. |

## Repositorio hermano `eco`

Crates compartidos por Selachi, Dronte y Quetzal. Están en `..\eco\crates`.

- `eco_canvas`: lectura y escritura de `.excalidraw`, geometría y comandos con deshacer. Sin UI.
- `eco_link`: enlace local entre las apps por named pipe y esquemas `quetzal://`, `dronte://` y `selachi://`. Solo Windows.
- `eco_notes`: formato de notas Markdown compartido, con enlaces, nombres y búsqueda. Sin GPUI.
- `eco_project`: identidad del proyecto en `.selachi\project.json`. Sin UI.
- `eco_sketch`: formas de Excalidraw como trazos (port de roughjs y perfect-freehand). Sin UI.
- `eco_tasks`: tareas, tableros y planes como Markdown, con reglas y toma atómica. Sin UI ni MCP.

## Documentación

- [docs/agentes.md](docs/agentes.md): conexión de agentes, herramientas y reglas.
