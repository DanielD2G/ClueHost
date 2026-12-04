# ClueHost — reglas del fork

ClueHost es el host de streaming de Clue. Es un fork de [Vibepollo](https://github.com/Nonary/Vibepollo), que a su vez viene de Sunshine y Apollo. Su único cliente es Clue, el fork de moonlight-android que vive en el repo `Clue`. Estas reglas valen para cualquier persona o agente que toque este código.

## Plataforma

- **ClueHost es solo para Windows.** El código, los drivers y las pruebas apuntan a Windows 11.
- El código que solo sirve en Linux o macOS se puede quitar cuando moleste. No hace falta mantenerlo compilando.

## Compatibilidad

- **ClueHost solo tiene que funcionar con Clue.** No hace falta compatibilidad con Moonlight, Artemis ni otros clientes.
- Tampoco hace falta seguir el comportamiento de Sunshine, Apollo o Vibepollo. Si una pieza de serie sobra o estorba, se cambia o se quita.
- El protocolo se puede cambiar como convenga. Un cambio que necesita al cliente se hace en los dos repos a la vez, con un PR en cada uno.
- Al quitar código de serie, se quita solo lo que queda muerto de verdad. Si no está claro que sobra, queda para otro cambio.

## Modos de inicio

- El host publica cuatro modos con IDs fijos (`src/launch_modes.h`). Clue los muestra arriba de la Library, separados de la lista de apps:
  - **Desktop**: una sola pantalla virtual que reemplaza al monitor del usuario (layout `exclusive`).
  - **Second screen**: agrega una pantalla virtual y deja el monitor encendido (layout `extended`).
  - **Mirror**: transmite el monitor del usuario tal cual, sin pantalla virtual.
  - **Xbox mode**: la pantalla de Desktop, con Windows en su modo Xbox (la experiencia de pantalla completa) mientras dura la sesión. Solo se publica si Windows lo soporta en esa PC.
- El modo Xbox lo activa y lo quita `cluehost-xbox-mode.exe` (`ui/cluehost-xbox-mode`), que el host corre como el usuario: `enter` es la última preparación de la sesión y `exit` la primera al terminar. `exit` también vuelve a poner las ventanas que Windows minimiza al salir del modo. Al arrancar, el host corre `recover`: si una sesión no llegó a terminar (el host se colgó) y Windows sigue en el modo que esa sesión puso, lo saca y repone las ventanas. Nunca toca un modo Xbox que puso el usuario.
- Las apps de la lista siempre reemplazan al monitor (`exclusive`), elija el cliente lo que elija.

## Build y pruebas

- Build: `export PATH=/c/msys64/ucrt64/bin:$PATH; ninja -C build sunshine`.
- Pruebas rápidas: `ctest -L fast` desde `build`.
- App nativa: desde `ui/`, `cargo test -p cluehost-app` y `cargo clippy -p cluehost-app`.
- Instalación local: `tools/clue/install.sh` (instala en `C:/ClueHost`, con el servicio `ClueHostService`).

## Repositorio

- Nunca se agregan al índice `third-party/build-deps`, `src_assets/common/assets/web/generated/*` ni `mockups/`. Se agregan archivos con rutas explícitas.
- `gh` apunta por defecto al repo de upstream: siempre se pasa `-R DanielD2G/ClueHost`.
