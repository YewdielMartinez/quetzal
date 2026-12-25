# Instalador de Quetzal (Inno Setup, por usuario, sin administrador)

Mismo enfoque que el instalador de Dronte.

## Construir en local

```powershell
./packaging/installer/build.ps1               # cargo build --release + stage + ISCC
./packaging/installer/build.ps1 -SkipBuild    # empaqueta el target\release\quetzal.exe existente
./packaging/installer/build.ps1 -Version 0.0.3
```

Salida: `packaging/installer/dist/Quetzal-Setup-<versión>.exe` y `SHA256SUMS.txt` (`dist/` y
`stage/` están en `.gitignore`). Requisito: `ISCC.exe` de Inno Setup 6; el script lo busca en
`$env:ISCC`, `PATH`, `%LOCALAPPDATA%\Programs\Inno Setup 6|7`, etc., o con `-IsccPath`.

El build usa el `.cargo/config.toml` de la carpeta padre (copia local de motion-kit-gpui y su gpui)
y necesita el repo `eco` junto a `quetzal`.

## Qué instala (`%LOCALAPPDATA%\Programs\Quetzal`)

| Archivo | Para qué |
|---|---|
| `quetzal.exe` | La aplicación |
| `quetzal.ico` | Icono de los accesos directos |
| `LICENSE.txt`, `THIRD-PARTY-NOTICES.txt`, `THIRD-PARTY-LICENSES.txt`, `licenses\` | Licencias (MIT, Apache-2.0 de gpui, OFL de las fuentes, índice de crates generado desde `cargo metadata`) |

Siempre crea el acceso en el menú Inicio y registra los enlaces `quetzal://` en
`HKCU\Software\Classes\quetzal` (se borra al desinstalar). Tareas opcionales: icono de escritorio
(desmarcada) y agregar `quetzal` al PATH del usuario (marcada). No crea `%APPDATA%\Quetzal` ni la
bóveda; la app los crea al arrancar.

## Tamaños de la versión 0.0.3

- `quetzal.exe`: 19 685 376 bytes (18,8 MiB).
- `Quetzal-Setup-0.0.3.exe`: 7 766 513 bytes (7,41 MiB), SHA-256
  `f5ea94783e1dbfdc0df3451f67bbcfa06c0159eadd5d0f4df3e2d16228fe2e11`.
- La instalación y la desinstalación aún no se han probado.

## Instalación y desinstalación silenciosas

```powershell
Quetzal-Setup-0.0.3.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /CURRENTUSER
Quetzal-Setup-0.0.3.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /TASKS="desktopicon,addpath"
& "$env:LOCALAPPDATA\Programs\Quetzal\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART                  # conserva %APPDATA%\Quetzal
& "$env:LOCALAPPDATA\Programs\Quetzal\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DELETEDATA     # borra %APPDATA%\Quetzal
```

La desinstalación interactiva pregunta si borrar también los datos (por defecto No). Las notas (la
bóveda, por defecto en Documentos\Quetzal) no se borran nunca. El `AppId` de `quetzal.iss` no debe
cambiar nunca: es lo que convierte un instalador nuevo en una actualización.

## Firma de código (pendiente del usuario)

No hay certificado: el instalador y el exe van sin firmar y SmartScreen avisará en la primera
ejecución. Con certificado, `build.ps1 -SignCommand 'signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /f cert.pfx /p ****'`
firma `quetzal.exe`, el instalador y el desinstalador.
