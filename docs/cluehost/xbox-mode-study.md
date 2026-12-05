# Estudio: activar el "modo Xbox" de Windows desde ClueHost

Fecha: 2026-12-04 · Rama: `feat/xbox-mode-study-129542` (basada en `origin/master` `0f226c53d`) · Estado: **estudio de viabilidad; la primera implementación está en [§11](#11-implementación) y su prueba con un stream real en [§11.1](#111-prueba-con-stream-2026-12-04)**. La investigación fue de solo lectura; después, con aprobación de Daniel, se corrió la prueba T1 (entrar y salir del modo dos veces, [§8](#8-prueba-en-vivo)).

Nombres: Microsoft lo lanzó en 2025 como "Xbox full screen experience" (FSE) y lo rebautizó "Xbox mode" el 2026-04-30. Por dentro, Windows lo sigue llamando `GamingFullScreenExperience` y `GamingPosture`. En este documento "modo Xbox" y "FSE" son lo mismo.

Cómo leer las marcas de evidencia:

- **[LOCAL]** lo leí en esta PC el 2026-12-04, en solo lectura (registro, paquetes, cadenas dentro de binarios, llamadas de consulta).
- **[MS]** lo dice Microsoft (Learn, soporte, blogs, o un header del SDK).
- **[COMUNIDAD]** ingeniería inversa o código de terceros.
- **[PROBADO]** lo vi en la prueba en vivo del 2026-12-04 ([§8](#8-prueba-en-vivo)).
- **[SIN PROBAR]** inferencia mía; necesita las pruebas pendientes de [§8.3](#83-pruebas-pendientes).

## Veredicto en 30 segundos

- **Es posible, y sin trucos.** Windows trae una API Win32 para entrar y salir del modo: `SetGamingFullScreenExperience(TRUE/FALSE)`, declarada en el header público `gamingexperience.h` del SDK. No hace falta simular Win+F11, ni tocar el registro, ni flags de características.
- **En esta PC el modo ya está disponible de fábrica.** Windows 11 26H2 (build 26300.9974) lo trae nativo. Las consultas de la API devuelven: soportado = sí, activo = no, se puede cambiar = sí.
- **Es la misma llamada que usan la app de Xbox y Game Bar** para su botón de entrar y salir: los dos binarios instalados importan esa función **[LOCAL]**.
- **Probado en vivo en esta PC:** la llamada entra en menos de 0,1 s y sale en unos 0,2 s, devuelve éxito, no muestra ningún diálogo, y funciona igual desde un proceso sin privilegios elevados. Explorer sigue corriendo; las demás ventanas quedan ocultas, no cerradas ([§8.1](#81-resultado-de-t1)).
- **La salida no deja el escritorio como estaba:** Windows minimiza todas las ventanas que había abiertas y deja la app de Xbox abierta. El ejecutable auxiliar tiene que recordar las ventanas y restaurarlas ([§8.2](#82-efectos-secundarios-de-la-salida)).
- **Falta probar con stream:** que el modo salga en la pantalla virtual a la resolución de la tablet, que funcione lanzado por el host, y el mando. Necesita la tablet ([§8.3](#83-pruebas-pendientes)).
- **Encaja sin tocar el host en C++ para el MVP:** una app más en `apps.json` cuyo comando previo entra al modo y cuyo comando posterior sale. Solo hay que escribir un ejecutable chico en Rust que haga la llamada.
- **Dificultad: baja.** MVP en 1 a 2 días; versión prolija (opción en la app, detección, recuperación tras un cuelgue) en 4 a 6 días.
- **Expectativa correcta:** en una PC de escritorio el modo Xbox es un cambio de interfaz, no de rendimiento. El ahorro de memoria que publicita Microsoft aplica a handhelds que arrancan directo en el modo.

---

## 1. Estado en esta PC

### 1.1 Versiones [LOCAL]

| Qué | Valor |
|---|---|
| Windows | Windows 11 Pro, versión **26H2**, build **26300.9974** |
| Canal | Sin inscripción en Insider (`HKLM\SOFTWARE\Microsoft\WindowsSelfHost\Applicability` vacío) |
| App de Xbox (`Microsoft.GamingApp`) | 2612.1001.25.0 |
| Gaming Services | 39.119.25001.0 |
| Game Bar (`Microsoft.XboxGamingOverlay`) | 7.326.11042.0 |
| `gamemode.dll` (implementa la API) | 10.0.26100.9818 |
| Equipo | ASUS de escritorio (chasis tipo 3), NVIDIA GeForce RTX 5080 |
| SDK de Windows instalado | 10.0.26100.0, incluye `gamingexperience.h` |

El build 26300 **no es un build Insider**: es la versión 26H2. Estuvo en el canal Dev/Experimental de enero a julio de 2026 y pasó a Release Preview el 2026-08-27 ([Flight Hub](https://learn.microsoft.com/en-us/windows-insider/flight-hub/), actualizado 2026-11-20) **[MS]**. La prensa ubica la disponibilidad general entre el 2026-09-29 y el 2026-10-21.

### 1.2 ¿Aparece el modo? [LOCAL]

| Señal | Resultado |
|---|---|
| `IsGamingFullScreenExperienceSupported()` | **1** (soportado) |
| `IsGamingFullScreenExperienceActive()` | **0** (ahora no está activo) |
| `CanSetGamingFullScreenExperience()` | **1** (se puede cambiar) |
| Página de Configuración | Existe: `SettingsPageGamingPosture`, identificador `gaming-fullscreen` |
| `HKCU\…\GamingConfiguration\ShowOnDesktopSwitcher` | `1`. Por el nombre, es "Mostrar el modo Xbox en la vista de tareas" (inferencia) |
| `HKCU\…\GamingConfiguration\SystemDialogResults` | `EnterGamingPostureConfirmation_NoReboot = 1`, `ExitGamingPostureConfirmation_Minimal = 1` |
| `GamingHomeApp`, `StartupToGamingHome` | No existen (son de la edición handheld) |
| `DeviceForm` en `HKLM\…\Windows NT\CurrentVersion\OEM` | No existe: Windows no trata a esta PC como handheld |
| Flags forzados (58989070, 59765208, 52580392, 50902630) | Ninguno: el modo llegó por la vía oficial |
| Política `DisableGamingFullScreenExperience` | No configurada |

Las tres consultas las hice desde PowerShell, con tu usuario, en tu sesión (sesión 1), con privilegios elevados. Son funciones sin argumentos que solo leen estado.

**No abrí** Configuración, la vista de tareas ni Game Bar para verlo con mis ojos, y no probé Win+F11. Por eso "aparece en Configuración → Juegos" es una conclusión a partir de la API y del registro, no una captura. Lo que sí vi, en la prueba, es el modo funcionando y el botón "Exit XBOX mode" de la app de Xbox.

Los dos valores de `SystemDialogResults` sugieren que **ya entraste y saliste del modo a mano alguna vez** y contestaste los diálogos de confirmación. Es una inferencia. Importa porque en la prueba no apareció ningún diálogo: en una PC donde nadie los contestó todavía, la primera entrada podría mostrarlo.

### 1.3 ¿Microsoft lo habilita en PCs de escritorio?

Sí, oficialmente **[MS]**:

- **2025-10-20:** sale para handhelds (artículo de soporte [KB5070297](https://support.microsoft.com/en-us/topic/windows-gaming-full-screen-experience-67fb8d12-5467-4a95-8adf-0a10789576ab)).
- **2025-11-21:** vista previa para notebooks, escritorios y tablets en el build Insider 26220.7271 ([Windows Insider Blog](https://blogs.windows.com/windows-insider/2025/11/21/full-screen-experience-expands-to-more-windows-11-pc-form-factors-for-windows-insiders/)).
- **2026-04-30:** pasa a llamarse "Xbox mode" y empieza el despliegue estable en Windows 11 24H2 y 25H2 ([Xbox Wire](https://news.xbox.com/en-us/2026/04/30/xbox-mode-pc-windows-11/)).
- **26H2 (build 26300):** viene nativo en toda la línea.

Los requisitos que publica Microsoft son dos: Windows 11 24H2 o posterior, y estar en un "mercado soportado". No publica la lista de mercados, ni versiones mínimas de la app de Xbox, ni pide un mando o una GPU en particular. El despliegue es gradual: el último cambio del modo (KB5132057, 2026-11-13) sigue bajo "Gradual rollout".

Consecuencia para ClueHost: **no se puede asumir que el modo existe por el número de build**. Hay que preguntarle a la API en cada PC.

### 1.4 Edición de escritorio contra edición handheld [MS]

| | Escritorio (esta PC) | Handheld |
|---|---|---|
| Opciones en Configuración | "Enable Xbox mode", "Show Xbox mode in Task View" | "Choose home app", "Enter Xbox mode on startup" |
| App de inicio | La app de Xbox, fija | Elegible (Xbox, Armoury Crate, etc.) |
| Arrancar directo en el modo | No | Sí |
| Apps de inicio diferidas, procesos en segundo plano limitados | No documentado | Sí, cuando arranca en el modo |

---

## 2. Cómo se activa de verdad

### 2.1 Qué hace Windows al entrar

- **Es una "postura" del shell, no otro shell.** El controlador vive en `twinui.pcshell.dll`, un módulo de Explorer (`pcshell\twinui\gamingposture\lib\gamingposturecontroller.cpp`, clase interna `Windows.Internal.GamingExperiences.Posture.GamingPostureController`) **[LOCAL]**.
- **Explorer sigue corriendo [PROBADO].** El mismo proceso `explorer.exe` (mismo PID) antes, durante y después. La barra de tareas y el escritorio quedan ocultos (`DWMWA_CLOAKED = 1`) y las demás ventanas también (`DWMWA_CLOAKED = 2`): no se cierran ni se minimizan al entrar. Que "reemplaza a Explorer" lo repite la prensa sin evidencia.
- **Arrancan procesos nuevos [PROBADO]:** `XboxPcApp`, `GameBar`, `GameBarFTServer` y `XboxGameBarWidgets`.
- **Lanza la app de inicio a pantalla completa.** El AUMID por defecto está escrito dentro del binario: `Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App` **[LOCAL]**.
- **Avisa a Game Bar** con `ms-gamebar://launch/?gamingFullScreen=shellReady` **[LOCAL]**. Es un aviso interno del shell, no una forma de entrar.
- **Cambia las reglas de ventanas [MS]:** se oculta la barra de tareas, se ve una sola ventana a la vez, las apps van a pantalla completa cuando pueden, las que no pueden quedan sobre fondo negro, y minimizar o maximizar no hacen nada.
- **Cambia el botón Guide del mando [MS]:** Windows se lo queda en exclusiva. Pulsación corta abre Game Bar, pulsación larga abre la vista de tareas.
- **Apps de inicio:** existe `HKCU\…\GamingConfiguration\Startup` (vacía acá) **[LOCAL]**. La opción "iniciar al salir al escritorio" solo está documentada para handhelds que arrancan en el modo **[MS]**. En un escritorio se entra con la sesión ya iniciada, así que las apps de inicio ya corrieron.

### 2.2 La API (la vía recomendada)

`C:\Program Files (x86)\Windows Kits\10\Include\10.0.26100.0\um\gamingexperience.h`, contrato `api-ms-win-gaming-experience-l1-1-*`, implementado en `System32\gamemode.dll` **[LOCAL]**:

```c
BOOL    IsGamingFullScreenExperienceSupported();
BOOL    IsGamingFullScreenExperienceActive();
BOOL    CanSetGamingFullScreenExperience();
HRESULT SetGamingFullScreenExperience(_In_ BOOL active);
HRESULT RegisterGamingFullScreenExperienceChangeNotification(routine, context, &registration);
VOID    UnregisterGamingFullScreenExperienceChangeNotification(registration);
```

Qué está respaldado por quién:

| Parte | Respaldo |
|---|---|
| Las seis funciones existen y tienen esta firma | **[MS]** header del SDK y [win32metadata PR #2354](https://github.com/microsoft/win32metadata/pull/2354) (2026-10-05) |
| `IsGamingFullScreenExperienceActive` y las dos de notificación | **[MS]** explicadas en [GDK: Game launchers and handhelds](https://learn.microsoft.com/en-us/gaming/gdk/docs/gdk-dev/pc-dev/handheld/handheld-launchers?view=gdk-2510) |
| Qué hace exactamente `Set…`, qué devuelve, quién puede llamarla | **Sin documentar.** Microsoft la declara pero no la describe |
| Game Bar la usa para su botón | **[LOCAL]** `GameBar.exe` contiene `ToggleFullScreenExperience: HRESULT: 0x%X, FSE %i -> %i` e importa `SetGamingFullScreenExperience` |
| La app de Xbox la usa | **[LOCAL]** `XboxPcAppCE.exe` tiene `WindowsFullScreenExperienceController` y carga las seis funciones |
| Un exe común, sin empaquetar y sin privilegios, puede llamarla | **[PROBADO]** desde PowerShell sin elevar devolvió `S_OK`. **[COMUNIDAD]** [DockSense](https://github.com/rozx/DockSense) y [AnyFSE](https://github.com/ashpynov/AnyFSE) hacen lo mismo |

Comportamientos conocidos de `SetGamingFullScreenExperience(TRUE)` **[COMUNIDAD]**:

- **Puede mostrar un diálogo de confirmación y quedarse bloqueada** hasta que el usuario conteste. Si elige "quedarse en el escritorio" devuelve `0x80004004` (`E_ABORT`).
- **La respuesta se guarda** en `HKCU\…\GamingConfiguration\SystemDialogResults`. Los nombres de los valores cambian según el build: AnyFSE usa `EnterGamingPostureConfirmation`; esta PC tiene `EnterGamingPostureConfirmation_NoReboot`.
- **En handhelds que arrancan en el modo** puede devolver `ERROR_FAIL_NOACTION_REBOOT` ("se aplica al reiniciar"). No aplica a un escritorio.

### 2.3 Todas las vías que busqué

| Vía | ¿Entra al modo? | Respaldo |
|---|---|---|
| `SetGamingFullScreenExperience(TRUE)` | **Sí** | Header **[MS]**, semántica **[COMUNIDAD]** y **[LOCAL]** |
| Win+F11 | Sí, pero **alterna**: hay que saber el estado antes | **[MS]** |
| Vista de tareas (Win+Tab) → "Xbox mode" | Sí, solo interfaz | **[MS]** |
| Game Bar → Configuración → botón | Sí, solo interfaz | **[MS]** |
| Botón en la app de Xbox | Sí, solo interfaz | Prensa |
| Pulsación larga del botón Xbox | Abre la vista de tareas, desde ahí se entra | **[MS]** |
| `ms-settings:gaming-fullscreen` | No, solo abre la página de Configuración | **[COMUNIDAD]** y **[LOCAL]** |
| `ms-gamebar:`, `ms-gamingoverlay:` | No. Microsoft: "Game Bar currently doesn't support URI activation" | **[MS]** |
| `xbox:`, `msxbox:`, `msgamingapp:`, `msgamepass:`, `msgamelaunch:` | No encontré ninguno que entre. Solo está documentado `msxbox://game/?productId=…` | **[LOCAL]** manifiesto |
| Argumentos o AUMID de la app de Xbox | Ninguno la arranca en el modo | Sin fuente |
| `windows.gaming:///home` | Activa la app de inicio; no está claro que entre al modo | **[COMUNIDAD]**, una sola fuente |
| WinRT o COM | Solo clases internas (`Windows.Internal.GamingExperiences.Posture.*`). No usar | **[LOCAL]** |
| Registro (`GamingHomeApp`, `StartupToGamingHome`) | No en caliente: se leen cuando arranca el shell, y son de la edición handheld | **[MS]** unattend, **[COMUNIDAD]** |
| Tareas programadas | No hay ninguna | **[LOCAL]** |

Simular Win+F11 queda como último recurso. Como alterna, un envío a ciegas puede sacarte del modo en vez de meterte. Además `SendInput` no atraviesa la pantalla de bloqueo ni UAC.

### 2.4 Detectar el estado [MS]

`IsGamingFullScreenExperienceActive()` para consultar y `RegisterGamingFullScreenExperienceChangeNotification()` para enterarse de los cambios. Es la parte mejor documentada.

---

## 3. Si una PC no lo trae de fábrica

En esta PC no hace falta nada de esto. Lo dejo para otras PCs donde corra ClueHost.

| Método | Qué cambia | Riesgo | Cómo se revierte |
|---|---|---|---|
| Activar "Recibir las actualizaciones más recientes…" en Windows Update | Adelanta el despliegue gradual | Ninguno, es oficial **[MS]** | Apagar la opción |
| `vivetool /enable /id:58989070,59765208` y reiniciar | Fuerza dos flags de características | Medio. No soportado. Los identificadores cambiaron tres veces en un año | `vivetool /disable /id:58989070,59765208` |
| `DeviceForm = 0x2e` en `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\OEM` | Hace que Windows crea que la PC es un handheld. Hoy solo sirve para desbloquear "Choose home app" y el arranque en el modo | Alto. Cambia cómo se comporta el teclado en pantalla; la herramienta de la comunidad instala un parche de toque simulado para compensar | Borrar el valor y reiniciar |
| Falsear el tamaño del panel (`physpanel`, o un driver de kernel) | Necesario solo en builds viejos (anteriores a 26100.8328, 26200.8328, 26300.7674) | Alto. APIs no documentadas o driver de kernel | Borrar la tarea programada |
| [XboxFullScreenExperienceTool](https://github.com/8bit2qubit/XboxFullScreenExperienceTool) | Automatiza todo lo anterior | Su propio README avisa de inestabilidad y posible reinstalación | Botón "Disable & Restore" |

Todo salvo la primera fila es **[COMUNIDAD]**. **No encontré ninguna fuente que diga si los flags o `DeviceForm` sobreviven a las actualizaciones de Windows.** Por el historial de cambios de identificadores, yo asumiría que no.

Recomendación: **ClueHost no debería forzar nada de esto en la PC de un usuario.** Si la API dice "no soportado", el modo no se ofrece y listo.

---

## 4. Cómo salir

### 4.1 Por programa

`SetGamingFullScreenExperience(FALSE)`. Es lo que hacen AnyFSE y DockSense **[COMUNIDAD]**. En PCs la salida es en caliente, sin reiniciar **[MS]**.

En la prueba **[PROBADO]** devolvió `S_OK` en unos 0,2 s, sin diálogo, y `IsActive` pasó a 0 enseguida. Pero el escritorio no vuelve tal cual: Windows minimiza las ventanas que había y deja la app de Xbox abierta. Detalle en [§8.2](#82-efectos-secundarios-de-la-salida).

El valor `ExitGamingPostureConfirmation_Minimal` de esta PC sugiere que existe un diálogo de salida que acá ya estaba contestado. En otra PC podría aparecer **[SIN PROBAR]**.

### 4.2 A mano (para cuando algo falla)

- Win+F11.
- Win+Tab → "Windows desktop". En builds nuevos la vista de tareas tiene una barra con "Exit to Desktop" **[MS]**.
- Pulsación larga del botón Xbox del mando → vista de tareas → salir. **Esto se puede hacer desde la tablet con el mando.**
- Game Bar → Configuración.
- Reiniciar: en un escritorio el modo no persiste entre reinicios, porque no existe "entrar al iniciar".

### 4.3 Si la sesión de streaming se corta con el modo activo

El modo es estado local de la PC. No depende de que haya un cliente conectado: **si el stream se corta, la PC sigue en modo Xbox.** Lo que pase después depende de cómo termina la sesión en el host:

| Cómo termina | Qué hace el host hoy | Efecto sobre el modo |
|---|---|---|
| "Salir de la app" desde Clue | `/cancel` → `proc_t::terminate()` (`src/process.cpp:3318`) corre los comandos posteriores enseguida | Sale al instante |
| Corte de red o cierre abrupto | `proc_t::pause()` (`src/process.cpp:3153`): la app y sus comandos previos **quedan vivos** para poder reanudar | **Sigue en modo Xbox** |
| Nadie reanuda | El vigilante de `src/clue_idle_session.cpp:25-52` llama a `terminate()` a los 10 minutos (`dd_paused_virtual_display_timeout_secs`, 600 por defecto) | Sale a los 10 minutos |
| Se cuelga `Sunshine.exe` | Los comandos posteriores viven solo en memoria: **se pierden** | Queda en modo Xbox hasta que alguien salga a mano o reinicie |

El caso del corte abrupto es coherente con lo que ya pasa hoy: con la disposición por defecto (`exclusive`) los monitores físicos también quedan apagados hasta que la sesión termina. El modo Xbox no empeora eso.

El caso del cuelgue sí necesita trabajo: ver [§5.5](#55-recuperación-si-el-host-se-cuelga).

---

## 5. Encaje con ClueHost

### 5.1 ¿Desde el servicio (SYSTEM) se puede disparar algo en la sesión del usuario?

Sí, y la infraestructura ya existe:

- `ClueHostService` (`tools/sunshinesvc.cpp`) corre en la sesión 0, pero lanza `Sunshine.exe` **dentro de la sesión interactiva**, con identidad SYSTEM (`sunshinesvc.cpp:103-125` y `:452-474`). Lo confirmé en vivo: `sunshine.exe` está en la sesión 1 como `NT AUTHORITY\SYSTEM` **[LOCAL]**.
- `platf::run_command` (`src/platform/windows/misc.cpp:1509-1615`) lanza procesos **con el token del usuario** (`WTSQueryUserToken` + `CreateProcessAsUserW`). Así corren hoy los comandos previos y posteriores no elevados.

La API es por usuario, así que hay que llamarla con el token del usuario. Dos formas:

| Forma | Precedente en el código | Riesgo |
|---|---|---|
| **A. Ejecutable auxiliar** lanzado con `platf::run_command` | El auxiliar del atajo de fin de stream (`src/platform/windows/end_stream_hotkey.cpp:114-170`) | Bajo. Es lo mismo que hace DockSense |
| **B. Llamar dentro de `Sunshine.exe` suplantando al usuario** | El estado del protector de pantalla (`misc.cpp:250-279`) | No sé si la API respeta la suplantación de hilo **[SIN PROBAR]** |

Recomiendo **A**. Además cumple con la regla de la casa de mantener el C++ del host al mínimo.

**No sirve pedírselo a `cluehost-app`:** el canal `\\.\pipe\ClueHost.Control` solo va de la app al host, el host no puede pedirle nada a la app, y no encontré nada que arranque la app al iniciar sesión, así que puede no estar abierta durante un stream.

### 5.2 Dónde entra como modo

Hoy el concepto más parecido es "Steam Big Picture al transmitir": la opción `steam_big_picture_on_stream`, la clase `src/steam_big_picture_stream_policy.h`, que se abre en `process.cpp:2817-2825` y se cierra en `:3437-3441`.

Tres formas de sumar el modo Xbox, de menor a mayor trabajo:

| Opción | Qué es | Cambios en C++ |
|---|---|---|
| **1. App en `apps.json`** | Una app "Modo Xbox" sin `cmd` (como "Desktop"), con comando previo `cluehost-fse enter` y comando posterior `cluehost-fse exit` | **Ninguno** |
| **2. Opción global** `xbox_mode_on_stream` | Copia el patrón de Big Picture: entra al lanzar cualquier app, sale en `terminate()` | Chicos: `config.cpp`, `process.cpp`, y el esquema en `tools/clue/gen_settings_schema.py` (la app Rust lo dibuja sola) |
| **3. Casilla por app** | "Lanzar en modo Xbox" en el editor de apps | Medianos: `process_context.h`, `parse()`, `control_apps.cpp`, `apps_store_json.cpp`, y `apps/model.rs` + `apps/mod.rs` en Rust |

La opción 1 sale directo del formato que ya existe. Así quedaría la entrada, calcada de la de Big Picture que viene en `src_assets/windows/assets/apps.json`:

```json
{
  "name": "Modo Xbox",
  "prep-cmd": [
    { "do": "C:\\ClueHost\\tools\\cluehost-fse.exe enter",
      "undo": "C:\\ClueHost\\tools\\cluehost-fse.exe exit",
      "elevated": false }
  ],
  "image-path": "xbox.png"
}
```

> **Ojo:** el editor de apps de `cluehost-app` solo maneja nombre, comando y carpeta de trabajo (`ui/cluehost-app/src/apps/model.rs:70-78`). Los comandos previos y posteriores hoy solo se editan en la interfaz web vieja o a mano en `C:\ClueHost\config\apps.json`. Para el MVP alcanza con agregar la entrada a mano o en el archivo semilla.

### 5.3 Pantalla virtual y resolución del cliente

El orden de arranque ya es el correcto (`src/nvhttp.cpp`):

1. Se crea la pantalla virtual con la resolución y los Hz del cliente (`:5978`).
2. El auxiliar de pantallas aplica la topología (`:6062-6091`).
3. Recién ahí corre `execute()` → comandos previos → `cmd` (`:6248`, `process.cpp:2571-2601`).

Y al terminar, los comandos posteriores corren **antes** de quitar la pantalla virtual (`process.cpp:3528-3546`). O sea: se entra al modo con la pantalla ya lista y se sale antes de desarmarla.

- **Disposición `exclusive` (la de por defecto):** la pantalla virtual es la única activa. El modo Xbox no tiene otra donde ir, y sale a la resolución del cliente **[SIN PROBAR, pero es el caso favorable]**.
- **Disposiciones `extended…`:** riesgo. La prensa (mayo de 2026) reporta que el modo usa la pantalla principal y **deja en negro las demás**. Con `extended_primary` la virtual es la principal, así que debería ir bien; con `extended` a secas, el modo saldría en el monitor físico.
- **Sin datos:** qué pasa si la resolución o la topología cambian con el modo activo (por ejemplo, al reanudar desde otro cliente). Una herramienta de la comunidad espera 5 segundos tras un cambio de pantallas antes de tocar el modo, lo que sugiere que es delicado.

### 5.4 Sesión de usuario, mando y teclado

- **Hace falta sesión iniciada.** El modo es del shell del usuario. El host ya difiere el lanzamiento si no hay nadie con sesión (`process.cpp:2405-2426`). Con la PC bloqueada no sé qué pasa **[SIN PROBAR]**.
- **El mando virtual se crea después de entrar al modo.** Los mandos nacen cuando llega el paquete de "mando conectado" del cliente (`src/input.cpp:1265-1306`), ya con el stream andando. Para la app de Xbox es como enchufar un mando con el modo ya abierto. Microsoft no exige un mando para entrar.
- **El botón Guide deja de llegarle al juego.** En el modo, pulsación corta abre Game Bar y larga abre la vista de tareas. Esto afecta a la emulación de Guide de ClueHost (`back_button_timeout`, `guide_button_key`). Lado bueno: desde la tablet se puede salir del modo solo con el mando.
- **Tipos de mando:** `x360`, `vhf_xbox` y `vhf_xbox_one` son los naturales. Sin datos sobre DualSense virtual dentro del modo.
- **Teclado:** si Clue manda Win+F11, alterna el modo. El host no intercepta esa combinación.
- **Con solo teclado y ratón** el modo se usa mal, según la prensa.

### 5.5 Recuperación si el host se cuelga

Lo que hace falta:

1. Al entrar, el auxiliar anota en un archivo que **fue ClueHost** el que entró (y solo si el modo no estaba ya activo).
2. Al salir, borra la marca. Si el modo ya estaba activo antes de la sesión, no lo toca.
3. Al arrancar el host, `cluehost-fse revert-pending` sale del modo si encuentra la marca.

La rama `feat/playnite-study-4bd7e7` tiene el mismo patrón para otra cosa (`cluehost-optimize revert-pending`, commit `aa5681474`). No está en `master`; lo cito solo como modelo.

Red de seguridad que ya existe sin hacer nada: un reinicio devuelve el escritorio normal.

### 5.6 El ejecutable auxiliar

`cluehost-fse.exe`, un crate chico en `ui/`, con cuatro órdenes: `status`, `enter`, `exit`, `revert-pending`.

- `ui/cluehost-app` usa `windows-sys 0.59`, que todavía no trae estas funciones (los metadatos se sumaron el 2026-10-05). Hay que declararlas a mano, o mejor **cargarlas en tiempo de ejecución** (`LoadLibraryExW` + `GetProcAddress` sobre `api-ms-win-gaming-experience-l1-1-0.dll`), así el exe no falla en un Windows que no las tenga.
- Antes de entrar: `IsSupported` y `CanSet`. Si alguna da falso, termina con error y un mensaje claro en el log.
- `Set…(TRUE)` puede bloquearse por el diálogo: el auxiliar necesita un tiempo límite. El host espera a cada comando previo, así que un auxiliar colgado frenaría el lanzamiento.
- Después de `Set…`, confirmar con `IsActive` (con unos reintentos).
- **Al entrar, guardar la lista de ventanas abiertas y no minimizadas; al salir, restaurarlas en el mismo orden.** Sin esto, cada sesión deja el escritorio con todo minimizado ([§8.2](#82-efectos-secundarios-de-la-salida)).
- Al salir, decidir qué hacer con la ventana de la app de Xbox, que queda abierta. Lo razonable: cerrarla solo si no estaba abierta antes de entrar.

---

## 6. Alternativas si no se puede

| Alternativa | Entrar | Salir | Notas |
|---|---|---|---|
| **Steam Big Picture** | `steam://open/bigpicture` | `steam://close/bigpicture` | **Ya está en ClueHost**: app semilla y opción `steam_big_picture_on_stream`. Problemas conocidos: se abre en el monitor físico si la virtual no es la principal ([Apollo #387](https://github.com/ClassicOldSong/Apollo/issues/387)); mandos duplicados con Steam Input |
| **Playnite Fullscreen** | `Playnite.FullscreenApp.exe --startfullscreen --hidesplashscreen` | `--shutdown` | Documentado ([argumentos de Playnite](https://api.playnite.link/docs/manual/advanced/cmdlineArguments.html)). El host ya tiene `playnite-fullscreen` (`process.cpp:2756-2794`) |
| **App de Xbox como ventana** | `explorer.exe shell:AppsFolder\Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App` | Sin orden de cierre limpia | No hay forma de forzar pantalla completa ni el modo compacto: no encontré clave de registro, archivo de ajustes ni argumento. El modo compacto es un botón dentro de la app |
| **Game Bar** | Solo Win+G o el botón Xbox | — | No admite activación por URI **[MS]** |
| **Reemplazar el shell** (GamesDows y similares) | Cambia `Winlogon\Shell` | Otro cambio de registro y cerrar sesión | Descartado: se aplica al iniciar sesión, afecta a toda la máquina, y si Explorer no arranca queda pantalla negra |

Si el modo Xbox no funcionara, **Big Picture es el equivalente que ya tenés**, y la opción 1 de [§5.2](#52-dónde-entra-como-modo) es exactamente como está definido hoy.

Un dato que vale para cualquier combinación: dentro del modo Xbox, Playnite Fullscreen (y según el reporte también la app de Xbox) puede arrancar en negro hasta que se selecciona su ventana ([issue #38](https://github.com/8bit2qubit/XboxFullScreenExperienceTool/issues/38)).

---

## 7. Veredicto

**Posible.** Sin trucos en esta PC: API de Microsoft en el SDK público, modo soportado de fábrica, sin flags ni registro. La única salvedad es que Microsoft declara la función pero no documenta cómo se comporta, así que el comportamiento fino hay que confirmarlo probando.

**Dificultad: baja.**

### Riesgos

| Riesgo | Gravedad | Mitigación |
|---|---|---|
| `Set…` sin documentar: Microsoft puede cambiarla | Media | La usan sus propias apps y está en los metadatos oficiales desde octubre de 2026. Cargarla en tiempo de ejecución y degradar si falta |
| Diálogo de confirmación que bloquea la primera entrada | Media | Tiempo límite en el auxiliar; pedir al usuario que entre una vez a mano. **No** escribir `SystemDialogResults`: los nombres cambian entre builds |
| No disponible en todas las PCs (despliegue gradual, mercados) | Media | Ofrecer el modo solo si `IsSupported` y `CanSet` dan verdadero |
| El modo queda activo si el host se cuelga | Media | Marca en disco + `revert-pending` al arrancar ([§5.5](#55-recuperación-si-el-host-se-cuelga)) |
| La salida deja todas las ventanas minimizadas y la app de Xbox abierta **[PROBADO]** | Media | El auxiliar guarda las ventanas al entrar y las restaura al salir. En la prueba, restaurarlas a mano funcionó |
| Algunas ventanas vuelven con otro tamaño **[PROBADO]** (NVIDIA App y Administrador de tareas, 1,5 veces más grandes) | Baja | Guardar también posición y tamaño, y reponerlos |
| Pantallas secundarias en negro con disposiciones `extended` | Media | Documentarlo; recomendar `exclusive` |
| Cambio de resolución o topología con el modo activo | Desconocida | Probarlo ([§8.3](#83-pruebas-pendientes), T5) |
| El botón Guide no llega al juego | Baja | Documentarlo. Es comportamiento de Windows |
| Ventanas extra de un juego (launchers, anticheat) ocultas o en negro | Baja a media | Es la regla de "una ventana a la vez" del modo |
| Sin reportes de nadie usando el modo con Sunshine, Apollo o Moonlight | — | Ausencia de reportes no es evidencia de que ande ni de que falle. Seríamos los primeros en documentarlo |

### Plan mínimo de implementación

Este era el plan antes de implementar. Lo que se hizo al final, como modo de inicio y no como app, está en [§11](#11-implementación).

1. **Pruebas con stream** ([§8.3](#83-pruebas-pendientes)): T2 a T6, con la tablet. Media hora. La parte sin stream (T1) ya pasó.
2. **`cluehost-fse.exe`** en `ui/` (Rust): `status`, `enter`, `exit`, con carga dinámica, tiempo límite, verificación, y guardado y restauración de ventanas. Un día a un día y medio.
3. **App "Modo Xbox"** en `apps.json` con comando previo y posterior. Sin tocar C++. Una hora. **Acá termina el MVP.**
4. **Recuperación:** marca en disco + `revert-pending` al arrancar el host (un cambio chico en `main.cpp`). Medio día.
5. **Producto:** opción global `xbox_mode_on_stream` copiando el patrón de Big Picture, o casilla por app. La app Rust muestra la opción solo si la API dice que está soportado. De 2 a 4 días según cuál de las dos.

---

## 8. Prueba en vivo

### 8.1 Resultado de T1

Corrida el 2026-12-04 a las 13:27, con aprobación de Daniel. Un monitor físico de 3840×2160, sin pantalla virtual y **sin stream activo**: el host reportaba un stream un minuto antes, pero su log muestra que ese cliente se desconectó solo a las 13:26:46, 39 segundos antes de la prueba. El log del host no registró nada durante la prueba.

Dos corridas, cada una entra, espera y sale:

| | Corrida 1 (PowerShell elevado) | Corrida 2 (PowerShell sin elevar) |
|---|---|---|
| `CanSet…()` antes | 1 | 1 |
| `Set…(1)` | `0x00000000` (`S_OK`) en 93 ms | `0x00000000` en 76 ms |
| `IsActive()` después de entrar | 1, de inmediato | 1, de inmediato |
| Diálogo de confirmación | No apareció | No apareció |
| Tiempo dentro del modo | 20 s | 12 s |
| `Set…(0)` | `0x00000000` en 164 ms | `0x00000000` en 215 ms |
| `IsActive()` después de salir | 0, de inmediato | 0, de inmediato |

La corrida 2 se lanzó con `runas /trustlevel:0x20000`, que es lo más parecido a cómo el host lanza un comando previo no elevado.

Lo que se vio con el modo activo:

- **La app de Xbox a pantalla completa** (3840×2160), en primer plano, con su biblioteca y un botón "Exit XBOX mode" arriba a la derecha.
- **`explorer.exe` con el mismo PID** (12568) antes, durante y después.
- **Barra de tareas y escritorio ocultos** (`DWMWA_CLOAKED = 1`). **Las otras diez ventanas abiertas ocultas** (`DWMWA_CLOAKED = 2`), sin minimizar y sin cerrar.
- **Procesos nuevos:** `XboxPcApp`, `GameBar`, `GameBarFTServer`, `XboxGameBarWidgets`.

### 8.2 Efectos secundarios de la salida

`Set…(0)` devuelve el escritorio, pero no como estaba:

- **Todas las ventanas que estaban abiertas quedan minimizadas.** Después de la primera salida se salvó solo la de ClueHost; después de la segunda, ninguna.
- **La app de Xbox queda abierta**, con su ventana y sus procesos (`XboxPcApp`, `GameBar` y compañía). Antes de la prueba solo corría `XboxPcAppFT` en segundo plano.
- **Apareció una ventana de Configuración** que antes estaba oculta. AnyFSE mata `SystemSettings.exe` antes de salir justamente por esto.
- **Dos ventanas cambiaron de tamaño:** NVIDIA App pasó de 1706×927 a 2559×1391 y el Administrador de tareas de 1381×844 a 2072×1266. Es un factor de 1,5, igual que la escala del monitor.

Lo que hice para dejarlo como estaba: restauré las diez ventanas con `ShowWindow(SW_RESTORE)`, de la de más abajo a la de más arriba según la foto previa. Volvieron a su posición y orden. **Quedaron sin revertir:** el tamaño de NVIDIA App y del Administrador de tareas, y la app de Xbox y Configuración, que siguen abiertas y minimizadas.

Conclusión para el diseño: el ejecutable auxiliar tiene que guardar ventanas, posiciones y tamaños al entrar y reponerlos al salir ([§5.6](#56-el-ejecutable-auxiliar)).

### 8.3 Pruebas pendientes

Necesitan la tablet conectada, así que no las puedo correr solo. Entran al modo de verdad: se ve en la tablet y tapa el escritorio.

#### Qué cambia y cómo se revierte

- **Cambia:** el estado del shell de tu sesión (escritorio ↔ modo Xbox). Al salir, las ventanas quedan minimizadas ([§8.2](#82-efectos-secundarios-de-la-salida)).
- **No cambia:** flags de características, claves de `HKLM`, apps de inicio. No reinicia.
- **Revertir**, en orden de preferencia: el paso 3 de abajo; el botón "Exit XBOX mode" de la app de Xbox; Win+F11; Win+Tab → "Windows desktop"; cerrar sesión o reiniciar.

#### Cómo llamar a la API a mano

Abrir PowerShell **sin elevar** y pegar el bloque de definición:

```powershell
Add-Type -Namespace W -Name Fse -MemberDefinition @'
[DllImport("api-ms-win-gaming-experience-l1-1-0.dll")] public static extern int IsGamingFullScreenExperienceActive();
[DllImport("api-ms-win-gaming-experience-l1-1-0.dll")] public static extern int CanSetGamingFullScreenExperience();
[DllImport("api-ms-win-gaming-experience-l1-1-0.dll")] public static extern int SetGamingFullScreenExperience(int active);
'@
```

1. Consultar (no cambia nada): `[W.Fse]::CanSetGamingFullScreenExperience()` debe dar `1`.
2. Entrar: `'{0:X8}' -f [W.Fse]::SetGamingFullScreenExperience(1)`. Anotar el valor devuelto, si apareció un diálogo, y cuánto tardó.
3. Salir: `'{0:X8}' -f [W.Fse]::SetGamingFullScreenExperience(0)`. Como el modo tapa la ventana, conviene dejar el paso 2 y el 3 en una sola línea con una espera en el medio:

```powershell
'{0:X8}' -f [W.Fse]::SetGamingFullScreenExperience(1); Start-Sleep 30; '{0:X8}' -f [W.Fse]::SetGamingFullScreenExperience(0)
```

#### Qué falta mirar

| Prueba | Pregunta que contesta |
|---|---|
| ~~**T1.** Sin stream~~ | **Hecha**, ver [§8.1](#81-resultado-de-t1) |
| ~~**T2.** Lo mismo con un stream activo a la tablet (disposición `exclusive`)~~ | **Hecha** con el modo ya implementado, ver [§11.1](#111-prueba-con-stream-2026-12-04) |
| ~~**T3.** Como comando previo y posterior de una app de prueba~~ | **Hecha** con el modo ya implementado, ver [§11.1](#111-prueba-con-stream-2026-12-04) |
| **T4.** Mando desde la tablet | ¿La app de Xbox ve el mando virtual? ¿Guide corto abre Game Bar y largo la vista de tareas? ¿Se puede salir solo con el mando? |
| **T5.** Cortar el stream (modo avión en la tablet) y reanudar | ¿El modo sigue ahí? ¿Aguanta el cambio de topología? ¿Sale a los 10 minutos? Desconectar y reanudar ya pasó ([§11.1](#111-prueba-con-stream-2026-12-04)); falta el corte de red y los 10 minutos. |
| **T6.** Bloquear la PC (Win+L) con el modo activo | ¿Qué se ve al desbloquear? |
| **T7.** (Opcional) La misma llamada suplantando al usuario desde un proceso SYSTEM | Solo si se quisiera la forma B de [§5.1](#51-desde-el-servicio-system-se-puede-disparar-algo-en-la-sesión-del-usuario) |
| **T8.** En una PC (u otro usuario) que nunca entró al modo | ¿Aparece el diálogo de confirmación en la primera entrada? ¿Qué devuelve `Set…` mientras espera? |

---

## 9. Qué no pude confirmar

- **Nada de diciembre de 2026.** Las fuentes más nuevas son del 2026-11-13 y 2026-11-20.
- **La lista de mercados soportados:** Microsoft no la publica.
- **Semántica oficial de `SetGamingFullScreenExperience`:** no existe documentación.
- **Si la API funciona bajo suplantación o desde la sesión 0:** sin fuente. Asumo que no desde la sesión 0.
- **Persistencia de los flags forzados** tras actualizaciones: sin fuente.
- **Páginas que no se pudieron abrir:** el artículo de Windows Central sobre doble monitor, "We Tried Xbox Mode" de LTT Labs, la wiki de Valve (los argumentos de Steam vienen de extractos de búsqueda) y los hilos de Reddit.
- **Proyectos de la comunidad:** leí el código de AnyFSE. De DockSense solo el README y un PR. OmniConsole no publica la parte que hace la llamada.

## 10. Fuentes principales

Microsoft:

- [Soporte: Xbox mode / Windows Gaming full screen experience (KB5070297)](https://support.microsoft.com/en-us/topic/windows-gaming-full-screen-experience-67fb8d12-5467-4a95-8adf-0a10789576ab)
- [GDK: Game launchers and handhelds](https://learn.microsoft.com/en-us/gaming/gdk/docs/gdk-dev/pc-dev/handheld/handheld-launchers?view=gdk-2510)
- [win32metadata PR #2354: Add gaming full-screen experience APIs](https://github.com/microsoft/win32metadata/pull/2354)
- [Xbox Wire, 2026-04-30: Xbox mode en PCs con Windows 11](https://news.xbox.com/en-us/2026/04/30/xbox-mode-pc-windows-11/)
- [Windows Insider Blog, 2025-11-21](https://blogs.windows.com/windows-insider/2025/11/21/full-screen-experience-expands-to-more-windows-11-pc-form-factors-for-windows-insiders/)
- [Flight Hub](https://learn.microsoft.com/en-us/windows-insider/flight-hub/) y [notas de KB5132057](https://learn.microsoft.com/en-us/windows-insider/release-notes/release-preview-24h2-25h2/build-26200-10066-26300-10066)
- [Unattend: Microsoft-Windows-Gaming-Configuration](https://learn.microsoft.com/en-us/windows-hardware/customize/desktop/unattend/microsoft-windows-gaming-configuration)
- [Policy CSP – Games (`DisableGamingFullScreenExperience`)](https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-games)
- [Game Bar: XboxGameBarWidgetControl (límite de activación por URI)](https://learn.microsoft.com/en-us/gaming/game-bar/api/xgb-widgetcontrol)

Comunidad:

- [AnyFSE](https://github.com/ashpynov/AnyFSE) ([GamingExperience.cpp](https://raw.githubusercontent.com/ashpynov/AnyFSE/main/src/App/GamingExperience.cpp)), [DockSense](https://github.com/rozx/DockSense), [OmniConsole](https://github.com/8bit2qubit/OmniConsole)
- [XboxFullScreenExperienceTool](https://github.com/8bit2qubit/XboxFullScreenExperienceTool), [fse-multimonitor](https://github.com/dizzi1222/fse-multimonitor)
- [Windows Latest, 2026-05-02](https://windowslatest.com/2026/05/02/how-to-force-enable-xbox-mode-in-windows-11-and-why-microsoft-hides-it-explained), [Pureinfotech, 2026-08-13](https://pureinfotech.com/windows-11-enable-xbox-full-screen-experience-any-pc/)
- [KitGuru, 2026-05-10 (monitores secundarios)](https://www.kitguru.net/gaming/joao-silva/early-xbox-mode-testing-reveals-single-monitor-limitation-for-windows-gamers/), [XDA, 2026-06-08](https://www.xda-developers.com/xbox-mode-is-perfect-for-handhelds-but-pc-gamers-should-skip-it/)
- [Gist AutoHotkey "XBOX FSE + Moonlight"](https://gist.github.com/smromain/a1e722f05958d82e87aacfe94d35acf5) (el único antecedente con streaming; usa Win+F11 con esperas fijas)

Las notas completas de la investigación web, con todas las citas, quedaron en la carpeta de notas compartida del grupo de sesiones (`xbox-mode-study/`). Ahí también están los logs, las capturas y los dos scripts de la prueba T1 (`xbox-mode-study/prueba-t1/`).

## 11. Implementación

Sobre este estudio y sobre el trabajo de los modos de inicio (`src/launch_modes.h`) quedó hecho el modo **Xbox mode**:

- **Host.** Es un cuarto modo de inicio, con ID fijo `2147483623`. Usa la misma pantalla que Desktop (virtual, layout `exclusive`). El host lo publica solo si el driver de pantalla está bien, si `cluehost-xbox-mode.exe` está junto a `sunshine.exe` y si `IsGamingFullScreenExperienceSupported()` responde que sí (`src/platform/windows/xbox_mode.cpp`).
- **Auxiliar.** `ui/cluehost-xbox-mode` (Rust) tiene tres comandos: `status`, `enter` y `exit`. El host corre `enter` como la última preparación de la sesión y `exit` como la primera al terminar, los dos con el token del usuario y sin elevar. Así reusa el ciclo de vida de los comandos de preparación de [§5.2](#52-dónde-entra-como-modo): la pantalla ya está lista al entrar, una desconexión no saca el modo, y el corte por inactividad sí.
- **Ventanas.** `enter` guarda las ventanas abiertas (posición, tamaño, orden) en `%LOCALAPPDATA%\ClueHost\xbox-mode.json`. `exit` las vuelve a poner después de salir, y cierra la app de Xbox si no estaba abierta antes: le pide que cierre si está a la vista y, si Windows ya la minimizó o no cerró en 2 segundos, termina su proceso. Como corre sin elevar, no puede reponer las ventanas de programas que corren como administrador: esas quedan minimizadas. Es la respuesta a los efectos de [§8.2](#82-efectos-secundarios-de-la-salida).
- **Si el modo ya estaba puesto** antes de la sesión, `exit` lo deja puesto.
- **Si el host se cuelga** con el modo activo, el modo queda puesto y el archivo guardado también. Al volver a arrancar, el host lo deshace ([§11.2](#112-recuperación-al-arrancar-el-host)).
- **Si Windows pide confirmación** y nadie responde en 20 segundos, `enter` falla y el inicio del modo falla con él: el cliente todavía no muestra la pantalla en ese momento.
- **Cliente.** Clue muestra el modo como un botón verde justo después de Desktop, en la fila de modos (`LaunchModes.XBOX_ID`).

### 11.1 Prueba con stream (2026-12-04)

Con aprobación de Daniel se instaló el host de esta rama en `C:\ClueHost` y la APK de `feat/xbox-mode` en la tablet (TB323FU, 3040×1904), y se corrió una sesión completa de Xbox mode. Todo lo que sigue salió del log del host, del auxiliar (`status`) y de capturas del escritorio y de la tablet.

| Paso | Resultado |
|---|---|
| El host publica el modo | Sí. `IsGamingFullScreenExperienceSupported()` responde bien desde el host, que corre como SYSTEM en la sesión del usuario. Clue muestra Desktop / Xbox mode / Second screen / Mirror. |
| Entrar | El host creó la pantalla virtual (3040×1904, reemplaza al monitor) y después corrió `cluehost-xbox-mode.exe enter` sin elevar. De ese comando a "launch complete" pasaron 0,8 s. No apareció ningún diálogo. |
| Qué se ve | La tablet muestra el inicio del modo Xbox a pantalla completa, a su resolución. La app de Xbox queda al frente y el resto de las ventanas ocultas. |
| Desconectar (Quick Menu → Disconnect) | El modo sigue activo y la pantalla virtual sigue puesta. Clue muestra "Xbox mode is running". |
| Reanudar | Tocar Xbox mode de nuevo reanuda en 1 s. El host no vuelve a correr `enter`. |
| Terminar (Quick Menu → Quit Session) | El host corrió `cluehost-xbox-mode.exe exit` antes de quitar la pantalla virtual. A los 1,4 s ya estaba quitando la pantalla. |
| Después | Modo inactivo, monitor de vuelta (`\\.\DISPLAY1`, 3840×2160), ninguna ventana minimizada de más, mismas posiciones y tamaños que antes, archivo de estado borrado. La app de Xbox ya estaba abierta antes de la sesión y quedó abierta, minimizada como estaba. |

Dos diferencias menores al volver:

- **Orden de las ventanas.** La ventana de Steam quedó arriba de las demás y la de ClueHost, que era la activa, quedó atrás. El resto mantuvo su orden. No se sabe si lo causa el auxiliar o las propias apps cuando vuelve el monitor.
- **Riot Client** quedó corrido 16 px (de `5,0` a `-11,-11`), con el mismo tamaño.

Con esto quedan contestadas T2, T3 y la primera mitad de T5 de [§8.3](#83-pruebas-pendientes). Sigue sin probar:

- **T4:** el mando. No había ninguno conectado a la tablet.
- **T5, segunda mitad:** que el corte por inactividad saque el modo a los 10 minutos, y un corte de red de verdad (se probó Disconnect).
- **T6:** bloquear la PC con el modo activo.
- **T8:** el diálogo de confirmación de la primera entrada. En esta PC ya no aparece.
- Que `exit` cierre la app de Xbox cuando no estaba abierta antes, y que respete un modo que ya estaba puesto. Las dos cosas están cubiertas solo por las pruebas unitarias del auxiliar.

### 11.2 Recuperación al arrancar el host

Es el punto 3 de [§5.5](#55-recuperación-si-el-host-se-cuelga). El auxiliar tiene un cuarto comando, `recover`, y el host lo corre al arrancar, como el usuario, antes de aceptar clientes (`platf::xbox_mode::recover()`, llamado desde `src/main.cpp`). El host espera a que termine, con un tope de 35 segundos, para que ninguna sesión nueva empiece en el medio.

Qué hace `recover` según lo que encuentra:

| Archivo guardado | Modo Xbox | Qué hace |
|---|---|---|
| No hay | Activo o no | Nada. Si el modo está activo, lo puso el usuario. |
| Hay, de una sesión que entró al modo | Activo | Lo mismo que `exit`: sale del modo, repone las ventanas y borra el archivo. |
| Hay, de una sesión que entró al modo | Inactivo | Solo borra el archivo. El usuario ya salió a mano o la PC se reinició, y las ventanas están donde él las dejó. |
| Hay, y dice que el modo ya estaba puesto antes de la sesión | Activo o no | Solo borra el archivo. |

Otros detalles:

- **Sin usuario con sesión iniciada** (el host arranca en la pantalla de inicio de sesión), el host no puede correr el auxiliar y sigue de largo. En ese momento Windows no está en modo Xbox. Si quedó un archivo viejo, lo borra un arranque posterior del host o lo reemplaza la siguiente sesión de Xbox mode.
- **Ventanas de otro arranque.** Cada ventana guardada lleva ahora la hora de inicio de su proceso, además del ID. Un identificador de ventana que Windows reusó para otro proceso no se toca.
- **Tamaños.** Las posiciones se guardan con la pantalla virtual ya puesta. Si el host se cuelga y la pantalla vuelve al monitor antes de la recuperación, las ventanas que no estaban maximizadas quedan con el tamaño que tenían en la pantalla virtual.
- **No cubierto:** una PC configurada para iniciar Windows en modo Xbox, que se reinicia a mitad de una sesión. Al recuperar, el host no distingue ese modo del que puso la sesión y lo saca.

Probado:

- Pruebas unitarias del auxiliar para los cuatro casos de la tabla y para el identificador reusado.
- En esta PC, a mano, las filas que no tocan el escritorio: sin archivo (no hace nada) y con un archivo viejo sin modo activo (lo borra y no mueve nada).
- Con el host instalado, la fila que sale del modo y la llamada del host al arrancar ([§11.3](#113-prueba-en-vivo-del-conjunto-2026-12-04)).

### 11.3 Prueba en vivo del conjunto (2026-12-04)

Se instaló en `C:\ClueHost` un build con los modos de inicio, el modo Xbox y la recuperación juntos, y se probó desde la tablet (TB323FU). Hubo cuatro rondas: las tres primeras encontraron fallas, que se arreglaron antes de reinstalar. Lo que sigue es el resultado de la última, salvo donde dice otra cosa.

| Prueba | Resultado |
|---|---|
| Desktop, Second screen, Mirror | Cada uno deja las pantallas esperadas en la PC y el monitor vuelve al hacer Quit Session. |
| Una app de la lista (Clue Bitrate Test) | Se abre sobre la pantalla virtual, la tablet la muestra, y al hacer Quit Session se cierra y vuelve el monitor. |
| Modo Xbox: entrar, desconectar, reanudar, salir | Entra en menos de 1 s. Disconnect deja el modo activo; reanudar no vuelve a correr `enter`. Quit Session corre `exit` y 1,2 s después el host ya quita la pantalla virtual. Queda el modo inactivo, la ventana abierta a la vista, la app de Xbox cerrada y el archivo de estado borrado. |
| Matar el host con el modo activo (`taskkill /F` a `sunshine.exe`, 3 corridas) | El servicio levanta el host en 3 s, el host corre `recover` (2 s) y a los 10 s de matarlo vuelve el monitor. Queda el modo inactivo, la ventana abierta a la vista, la app de Xbox cerrada y el archivo de estado borrado. |

Las fallas que aparecieron en las rondas anteriores, todas en el auxiliar:

- **La app de Xbox quedaba abierta.** Con la app a la vista, su ventana está dentro de un marco de `ApplicationFrameHost.exe` y el auxiliar la buscaba por proceso. Además, Windows suele minimizarla al salir del modo, y una app de la Store minimizada no responde al pedido de cierre. Ahora el auxiliar le pide que cierre si está a la vista y, si está minimizada o no cerró en 2 segundos, termina su proceso.
- **Una ventana quedaba oculta después de matar el host.** No estaba minimizada, pero Windows no la dibujaba hasta que se la elegía en la barra de tareas. Pasó una vez, cuando el auxiliar repuso la ventana mientras Windows todavía salía del modo. Ahora el auxiliar repite el restaurado, con tope de 5 segundos, hasta que las ventanas quedan a la vista, y activa las que siguen ocultas. En las tres corridas de la última ronda no volvió a pasar.
- **Un arreglo que hubo que deshacer.** En la primera ronda una ventana quedó minimizada después de matar el host, y se cambió el orden de arranque para quitar la pantalla virtual antes de `recover`. La causa era otra (el primer límite de abajo), y el orden nuevo dejaba las ventanas con el tamaño de la pantalla virtual. Se volvió al orden original: primero `recover`, después la limpieza de pantallas.

Límites conocidos:

- **Ventanas de programas que corren como administrador.** El auxiliar corre sin elevar y Windows no lo deja mover esas ventanas: después de una sesión de modo Xbox pueden quedar minimizadas. Se decidió no elevar el auxiliar, porque sería un programa elevado que lee un archivo que el usuario puede escribir.
- **Tamaño de las ventanas.** En cualquier sesión que reemplaza al monitor (Desktop, una app, modo Xbox), Windows agranda el Bloc de notas hasta llenar la pantalla virtual, y después queda llenando el monitor. Pasa sin el auxiliar. Se vio solo con el Bloc de notas.

Sigue sin probar lo mismo que en [§11.1](#111-prueba-con-stream-2026-12-04), menos el cierre de la app de Xbox: el mando, el corte por inactividad, un corte de red de verdad, bloquear la PC con el modo activo y el diálogo de confirmación de la primera entrada.
