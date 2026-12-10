# Revelador

Revelador RAW ligero para macOS Intel (Monterey). Compilación solo vía GitHub Actions.

## LibRaw como submódulo (recomendado)

Desde cualquier equipo con git:

    git submodule add https://github.com/LibRaw/LibRaw.git vendor/LibRaw
    git -C vendor/LibRaw checkout 0.22.3
    git add .gitmodules vendor/LibRaw && git commit -m "Añadir LibRaw 0.22.3"

Si el submódulo no está registrado, el workflow clona LibRaw (`LIBRAW_TAG`) por su cuenta.

## Primer uso de la app descargada

La app no está notarizada. En Monterey: clic derecho → Abrir, o

    xattr -dr com.apple.quarantine /Applications/Revelador.app

## Atajos (Fase 1)

| Tecla | Acción |
|---|---|
| X | Antes/Después (toque = alterna, mantener = temporal) |
| ← / → | Foto anterior / siguiente de la carpeta |
| O | Abrir archivo (también arrastrar y soltar) |
