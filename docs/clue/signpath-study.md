# Firmar ClueHost con SignPath Foundation: estudio

Estado al 4 de diciembre de 2026. Es solo estudio: no cambia código ni CI, y no se envió ninguna postulación.

## La respuesta corta

**Todavía no podemos postularnos. Probablemente sí podamos después del primer release, con una condición abierta sobre los drivers.**

- **Lo que hoy nos frena:** SignPath Foundation pide que el proyecto ya esté publicado en la forma que se quiere firmar, y para programas ejecutables pide una reputación verificable. ClueHost se creó el 2 de diciembre de 2026 y no tiene ningún release. Nos postulamos después de publicar `0.1.0` (con la firma autofirmada) y de juntar algo de uso visible.
- **La condición abierta:** los términos prohíben firmar binarios de otros proyectos con nuestra cuenta. El catálogo `.cat` del gamepad VHF y el de la pantalla virtual los produce otro proyecto (`Nonary/libvirtualgamepad` y `libvirtualdisplay`). Vibepollo los puede firmar porque Nonary mantiene los tres repos. Nosotros no. Hay dos salidas: **preguntarle a SignPath por escrito** en la postulación, o **compilar el paquete del driver desde el código fuente en nuestro CI**, para que el catálogo sea un artefacto nuestro. Mientras no esté resuelto, el instalador y nuestros binarios sí se pueden firmar con SignPath, y los drivers siguen con el certificado autofirmado de ClueHost.
- **Si se resuelve**, la firma de SignPath Foundation alcanza para instalar el gamepad en una PC limpia sin tocar `Root`: es un driver UMDF (modo usuario), así que no necesita firma de Microsoft, y basta con agregar el certificado del publicador a `TrustedPublisher`. Eso es lo que hace Vibepollo hoy.

## 1. Requisitos de SignPath Foundation

Fuente principal: los términos, <https://signpath.org/terms>. El formulario está en <https://signpath.org/apply>.

| Requisito | Qué dice | ClueHost hoy |
| --- | --- | --- |
| Licencia | Licencia open source aprobada por la OSI, sin doble licencia comercial, para todos los componentes. | ✅ GPL-3.0. El driver VHF es MIT. |
| Sin partes propietarias | El proyecto no puede tener componentes propietarios. | ⚠️ Hay que revisar qué se empaqueta. `nvngx_truehdr.dll` (runtime de NVIDIA) es propietario. El `build.ps1` de #6 no lo pide, pero tampoco lo excluye: hay que confirmarlo en un payload real antes de postular. |
| Ya publicado | El proyecto "must already be released in the form that should be signed". | ❌ No hay ningún release. Se cumple con `0.1.0`. |
| Reputación | Para ejecutables piden "a certain verifiable reputation". El formulario pide enlaces que muestren que el proyecto es usado o confiable (prensa, descargas, estadísticas de GitHub). No publican números. | ❌ Repo de 2 días, sin descargas. La decisión queda a criterio de la fundación. |
| Mantenimiento | Proyecto mantenido activamente. | ✅ |
| Quién se postula | El equipo que firma tiene que desarrollar el proyecto y ser dueño del repo. No dice que un mantenedor solo no pueda. | ✅ Daniel es el dueño de `DanielD2G/ClueHost`. No está confirmado que acepten proyectos de una sola persona, pero Vibepollo tiene a una sola persona en todos los roles. |
| Forks | Se puede firmar una versión modificada de otro proyecto si el original publica builds firmados, si el fork es visible (por ejemplo el fork de GitHub), si las ramas que se firman salen de ramas que el original firma, y si se revisa el código que entra del original. | ✅ Es fork de GitHub de `Nonary/Vibepollo`, que firma con SignPath Foundation. ⚠️ `master` ya se separó bastante del original; conviene explicarlo en la postulación. |
| Binarios de terceros | Solo se firma lo que se compila del código propio. Los binarios de otros proyectos no se firman con nuestra cuenta, pero sí pueden ir sin firmar dentro de un instalador firmado. | ⚠️ El `.cat` del gamepad y el de la pantalla virtual (ver la sección 2). |
| Exclusiones | Malware o software no deseado, herramientas que explotan o evitan seguridad, cambios en el sistema sin avisar, instaladores sin desinstalador, recolección de datos sin política de privacidad. | ✅ El instalador avisa lo que instala (servicio, drivers, firewall) y tiene desinstalador. |
| Política de firma publicada | Una sección o enlace "Code signing policy" en la página principal y en la de descargas, con la frase de crédito, los roles y la privacidad. | ❌ Falta. Hay un borrador en el anexo A. |
| Roles | Autores, revisores (todo cambio de alguien que no es committer se revisa) y aprobadores (cada pedido de firma lo aprueba alguien de confianza). | ✅ Daniel en los tres roles, como Nonary en Vibepollo. |
| MFA | Todo el equipo usa autenticación de dos factores en SignPath y en el repo. | ❓ Daniel lo confirma. |
| Metadatos | El nombre de producto de los binarios firmados tiene que coincidir con el nombre del proyecto, y la versión tiene que ser la misma en todo el build. | ❌ Los binarios C++ dicen `ProductName = Vibepollo` (`project(Vibepollo ...)` en `CMakeLists.txt`, que usa `src/platform/windows/windows.rc`). Los binarios Rust no tienen recurso de versión. Hay que corregirlo antes del primer pedido de firma. |

La fundación revisa la reputación y el control del proyecto una sola vez, al principio. Puede suspender la cuenta sin aviso y revocar el certificado si se rompen los términos (<https://signpath.org/terms>).

## 2. Cómo lo hace Vibepollo, y qué cambia para un fork

ClueHost heredó toda la integración de Vibepollo. Está en el repo, aunque nuestro CI no la usa:

- [`docs/signpath/README.md`](../signpath/README.md) explica el flujo.
- [`docs/signpath/msi-file-apollo.artifact-config.xml`](../signpath/msi-file-apollo.artifact-config.xml) y [`setup-exe.artifact-config.xml`](../signpath/setup-exe.artifact-config.xml) son copias de las configuraciones del portal.
- [`.github/actions/signpath-submit-and-wait/action.yml`](../../.github/actions/signpath-submit-and-wait/action.yml) envía el pedido con `signpath/github-action-submit-signing-request` v2 y espera el resultado.
- [`.github/workflows/sign-release.yml`](../../.github/workflows/sign-release.yml) y [`ci-windows.yml`](../../.github/workflows/ci-windows.yml) arman el release.

El README de `docs/signpath/` dice arriba "Historical… SignPath publication is disabled". Ese aviso entró el 29 de septiembre de 2026 (commit `12e939847`), pero no refleja lo que pasa en el original: `sign-release.yml` pasa `require_signpath_signing: true` con la política `release-signing`, y en `Nonary/Vibepollo` corrió con éxito el 19 de noviembre de 2026 para el release estable 2.18.9 (`gh run list --workflow sign-release.yml`). Las nightlies no usan SignPath: firman el gamepad con un certificado autofirmado (`docs/daily-prereleases.md`). El README de Vibepollo sigue teniendo su "Code signing policy" con SignPath.

**El flujo de Vibepollo:**

1. Un job descarga una sola vez el release fijado de `libvirtualgamepad`, que viene **sin firmar a propósito**. Su release dice: "Unsigned Windows x64 producer package for downstream SignPath signing". Verifica el tag, los cuatro archivos, los hashes, el `release-lock.json` y que el `.cat`, la DLL y la herramienta de setup estén sin firmar.
2. El build arma el MSI sin firmar y lo sube como artefacto de GitHub Actions.
3. **Pedido 1, `msi-file-apollo`:** SignPath firma por dentro del MSI cada binario propio, el `.cat` de la pantalla virtual, el `.cat` del gamepad y `VibeshineVhfGamepadDeviceSetup.exe`, y después el MSI. **No firma** las DLL de los drivers, porque el catálogo tiene su hash y firmarlas rompería la instalación. Tampoco firma binarios de otros (`nefconc.exe`, SudoVDA, `nvngx_truehdr.dll`).
4. Se recompila el bootstrapper con el MSI firmado adentro. **Pedido 2, `setup-exe`:** SignPath firma el `.exe` de afuera.
5. Cada pedido espera una aprobación manual en el portal. El MSI se aprueba primero.
6. Un paso de CI verifica las firmas, que la DLL del gamepad siga igual y que el catálogo valide.
7. En la PC, el `install.ps1` del gamepad exige que el `.cat` y la herramienta de setup estén firmados por el mismo certificado, con sujeto `SignPath Foundation`, y recién entonces agrega ese certificado exacto a `LocalMachine\TrustedPublisher` y llama a `pnputil`. No toca `Root`.

El manifiesto del paquete lo declara con `signing.channel = "msi-request-signing"`. Es lo que en la tarea se llamó el "release-lock del gamepad".

**Qué cambia para ClueHost:**

- **El proyecto propio:** sí, la regla de forks nos deja tener nuestro propio proyecto en SignPath Foundation. Sería otra organización y otro proyecto, con su postulación aparte. No se hereda nada de la cuenta de Vibepollo.
- **El gamepad y la pantalla virtual:** el punto débil. Vibepollo firma esos catálogos porque son de su mismo dueño, así que cuentan como "su propio código". Para nosotros son de otro proyecto, y los términos dicen que los binarios de otros "must not be signed using your subscription". El productor los publica sin firmar justamente para que los firme quien empaqueta, pero eso no cambia los términos de SignPath. Las salidas, en orden de preferencia:
  1. **Preguntar en la postulación** si podemos firmar el catálogo de un driver MIT de terceros, que el productor publica sin firmar para que lo firme quien lo empaqueta (el texto va en el anexo B). Si dicen que sí, seguimos el mismo flujo que Vibepollo.
  2. **Compilar el driver en nuestro CI:** un fork de `libvirtualgamepad` como submódulo, compilado con el WDK en un runner de GitHub, con el catálogo generado por `Inf2Cat`. El catálogo pasa a ser un artefacto compilado de código que mantenemos. Cuesta mantener ese build. `libvirtualdisplay` ya es submódulo de este repo.
  3. **Dejar los drivers con el certificado autofirmado** de ClueHost y firmar con SignPath solo el instalador y nuestros binarios.
- **La pantalla virtual:** hoy viene firmada por su productor con un certificado autofirmado, "Sunshine Virtual Display Release Signing". Firmar de nuevo ese catálogo choca con la misma regla. Si se deja como está, su certificado sigue entrando en `Root`.

## 3. Qué se puede firmar, y el driver en una PC limpia

| Archivo | ¿Se puede firmar? | Notas |
| --- | --- | --- |
| `ClueHostSetup-<ver>.exe` | ✅ | `<pe-file>`, en un pedido aparte, después de compilarlo con el payload firmado. |
| Binarios propios (`sunshine.exe`, `cluehost-app.exe`, `cluehostctl.exe`, `sunshinesvc.exe`, `sunshine_wgc_capture.exe`, `uninstall.exe`, `zlib1.dll`) | ✅ | Dentro de `payload.zip`, con `<zip-file>` y un `<pe-file>` por binario. SignPath entra en ZIP y MSI, pero no en recursos compilados dentro de un exe (<https://docs.signpath.io/artifact-configuration/reference>). |
| `.cat` de un driver | ✅ técnicamente, con `<catalog-file>` | ⚠️ Sujeto a la regla de terceros (sección 2). |
| DLL de un driver que el catálogo hashea | ❌ No hay que firmarla | Cambiaría el hash y el driver no instalaría. |
| Capa Vulkan HDR | ⚠️ Depende | La x86 se compila en nuestro build desde el submódulo `libvirtualdisplay`; la x64 viene del release del productor, así que cae en la regla de terceros. |
| Binarios de otros proyectos | ❌ No con nuestra cuenta | Pueden ir sin firmar dentro del instalador firmado. |

**¿Instala en una PC limpia con solo `TrustedPublisher`?** Sí, para este driver:

- **El tipo de driver:** el paquete fijado (beta.10) es **solo UMDF**, un driver de modo usuario. Está en [`packaging/windows/driver_install_safety.md`](../../packaging/windows/driver_install_safety.md) y en `docs/signpath/README.md`, sección "UMDF mouse input". Usa `vhf.sys`, que es un driver de kernel de Microsoft que ya viene con Windows y está firmado por Microsoft (<https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/virtual-hid-framework--vhf->).
- **La firma de Microsoft:** la exigencia de firma de Microsoft (atestación o WHQL desde Windows 10 1607 con Secure Boot) es para drivers de **kernel** (<https://learn.microsoft.com/en-us/windows-hardware/drivers/install/kernel-mode-code-signing-policy--windows-vista-and-later->). Para instalar el paquete, el catálogo tiene que estar firmado por WHQL o por un certificado de una CA confiable (<https://learn.microsoft.com/en-us/windows-hardware/drivers/install/pnp-device-installation-signing-requirements--windows-vista-and-later->). El certificado de SignPath Foundation cumple eso.
- **El aviso de instalación:** sin aviso, Windows instala si el publicador está en `TrustedPublisher` de la máquina (<https://learn.microsoft.com/en-us/windows-hardware/drivers/install/signature-categories-and-driver-installation>, <https://learn.microsoft.com/en-us/windows-hardware/drivers/install/trusted-publishers-certificate-store>). Como la cadena ya termina en una raíz que Windows conoce, no hace falta tocar `Root`.
  - Ningún documento dice esta combinación con todas las letras. Es una inferencia de esos dos documentos, y es lo que Vibepollo hace en producción.
  - No lo probé en una VM.
- **Excepciones:** Windows en modo S exige catálogos WHQL, así que ahí no instala.
- **Si cambia el paquete:** si un release futuro de `libvirtualgamepad` vuelve a traer un `.sys` propio (en el código fuente existe `driver/mouse_mapper`), ese archivo necesitaría la firma de Microsoft por Partner Center, que exige un certificado EV a nombre del publicador. SignPath Foundation no sirve para eso.

**Dos advertencias de los documentos de Microsoft:**

- Microsoft recomienda agregar certificados a `TrustedPublisher` solo en sistemas internos, no en paquetes que se distribuyen. Vibepollo lo hace igual.
- El certificado es de "SignPath Foundation" y lo comparten todos sus proyectos. Agregarlo a `TrustedPublisher` hace que Windows instale sin preguntar cualquier driver firmado por cualquier proyecto de la fundación. El certificado autofirmado de ClueHost en `Root` es peor: autoriza cualquier cosa firmada con esa clave.

## 4. Requisitos del pipeline

- **Build verificable (origin verification):** es obligatorio para open source. SignPath verifica que el artefacto salió de nuestro repo, de una rama permitida (por ejemplo `master`), y de qué commit y qué job (<https://docs.signpath.io/origin-verification>). Los scripts de build y el CI cuentan como código y se revisan.
- **Runners:** todos los jobs que llevan al pedido de firma tienen que correr en runners hospedados por GitHub (<https://docs.signpath.io/trusted-build-systems/github>). Nuestro `ci-windows.yml` ya cae en `windows-2022` fuera de `Nonary/Vibepollo`. No hay que activar `use_self_hosted`.
- **Cómo se envía:** `actions/upload-artifact` v4 o más nuevo, y después `signpath/github-action-submit-signing-request` con `github-artifact-id`, `organization-id`, `project-slug`, `signing-policy-slug` y `artifact-configuration-slug`. El token va como secreto (`SIGNPATH_API_TOKEN`). La acción heredada ya hace esto.
- **Aprobación manual:** cada release necesita una aprobación manual por pedido. Con dos pedidos (payload y setup), son dos aprobaciones en el portal. Vibepollo espera hasta 1 hora por pedido en `sign-release.yml`, y 5 h 45 min en el flujo de `ci-windows.yml`.
- **Límites:** no están publicados para el programa open source. Como referencia, el plan pago Starter da 20 pedidos de release y 100 de prueba por proyecto por año, con hasta 100 archivos por pedido (<https://about.signpath.io/product/editions-explained>). No pude confirmar si aplica a la fundación. No encontré límite de tamaño de archivo.
- **Políticas:** `test-signing` usa un certificado de prueba, y sirve para armar el CI sin gastar releases; `release-signing` usa el certificado real (<https://docs.signpath.io/signing-code>).

## 5. El trámite

- **Formulario:** <https://signpath.org/apply>. Pide:
  - el proyecto: nombre, URL del repo, página principal, página de descargas (tiene que mencionar SignPath Foundation), política de privacidad (si se recolectan datos) y Wikipedia (opcional);
  - eslogan, categoría, descripción y reputación;
  - tipo de mantenedor y sistema de build;
  - nombre, apellido y email de quien será el usuario de SignPath, empresa (opcional) y cómo los conociste;
  - y aceptar el código de conducta, reconocer que los certificados salen a nombre de SignPath Foundation y pueden revocarse, y el consentimiento de datos.
- **Tiempo de respuesta:** no está publicado. No lo pude confirmar.
- **Después de la aprobación:** crean el usuario en SignPath. Los pasos siguientes no están documentados en las páginas públicas. Por Vibepollo sabemos que hay que configurar en el portal el proyecto, el sistema de build de GitHub, las configuraciones de artefactos y las políticas.
- **Lo que ve el usuario:** el publicador es **"SignPath Foundation"**, no "ClueHost". SignPath no es una CA y no emite certificados a nombre de los proyectos (<https://signpath.org/terms>). La clave queda en el HSM de SignPath. No pude confirmar si el certificado es OV o EV, ni qué CA lo emite.
- **SmartScreen:** SignPath no publica nada sobre la reputación en SmartScreen. Al ser un certificado compartido, la reputación del publicador es compartida. Microsoft dice que la reputación se arma con el tiempo, por publicador y por hash, y que EV ya no la saltea (<https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation>).

## 6. Si todavía no somos elegibles

**Qué falta y cuándo:**

| Falta | Cuándo |
| --- | --- |
| Un release público | Con `0.1.0`, firmado con el certificado autofirmado. |
| Reputación | Unas semanas después: descargas del release, uso de Clue, alguna mención fuera de GitHub. No hay un número. |
| Política de firma en el README | Cuando quieras. El texto está en el anexo A; conviene publicarla junto con la postulación. |
| `ProductName = ClueHost` en todos los binarios, y versión en los binarios Rust | Antes del primer pedido de firma, en un PR de código. |
| Respuesta sobre los catálogos de terceros | En la postulación (anexo B). |

**Alternativas:**

| | SignPath Foundation | Azure Artifact Signing (antes Trusted Signing) | Certificado comprado |
| --- | --- | --- | --- |
| Costo | Gratis | Basic USD 9,99 por mes, 5.000 firmas; Premium USD 99,99 por mes (<https://prices.azure.com/api/retail/prices?$filter=serviceName%20eq%20'Trusted%20Signing'>). No acepta suscripciones gratuitas ni patrocinadas. | Certum Open Source: unos EUR 69 con lector y tarjeta, solo para personas con un proyecto open source, no comercial (<https://shop.certum.eu/open-source-code-signing.html>). OV comercial: USD 129 a 220 por año (SSL.com, revendedores de Sectigo; el precio para personas no está publicado). |
| Identidad | La revisa la fundación; el certificado es de la fundación. | Personas: **solo Estados Unidos y Canadá**. Organizaciones: Estados Unidos, Canadá, UE, Reino Unido y otros países listados. **Argentina no está** (<https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart>). | Documento, comprobante de domicilio y validación. Certum no lista restricción de país. |
| Publicador visible | "SignPath Foundation" | El nombre validado. | El nombre de Daniel (Certum agrega "Open Source Developer"). |
| Drivers UMDF | Técnicamente sí; la regla de terceros está abierta. | Firma todo lo que firma SignTool, `.cat` incluido. Los certificados duran unos días, así que no sirve fijar la hoja en `TrustedPublisher`. | Sí. Hay que agregar el certificado a `TrustedPublisher` en cada renovación. |
| Clave | En el HSM de SignPath. | Gestionada por Azure. | En hardware desde junio de 2023: token o HSM en la nube (<https://cabforum.org/working-groups/code-signing/requirements/>). Los certificados duran 459 días como máximo desde 2026. |
| CI | GitHub Actions con origin verification. | Acción de Azure en CI. | Con token físico no sirve para CI hospedado; hace falta la firma en la nube del proveedor (costo aparte). |

**No pude verificar:** los precios de SSL.com para personas y su firma en la nube (eSigner), el precio directo de Sectigo, ni si Certum en la nube (SimplySign) se puede usar desde GitHub Actions sin intervención manual.

**Lectura:** para alguien en Argentina, Azure queda descartado. Entre SignPath Foundation (gratis, con la duda de los drivers) y Certum Open Source (barato, con el nombre de Daniel, pero difícil de automatizar en CI), SignPath es la mejor opción si resuelve la duda de los drivers.

## 7. Plan de migración desde el certificado autofirmado de ClueHost

Parte de lo que entra con `DanielD2G/ClueHost#6`: CI firma el `.cat` y la herramienta de setup del gamepad con un PFX autofirmado guardado como secreto; el instalador pide consentimiento para ese thumbprint y lo agrega a `Root` y `TrustedPublisher`, anotando qué había antes.

**En CI:**

1. Agregar los secretos y variables de SignPath: `SIGNPATH_API_TOKEN`, el ID de la organización, el proyecto y las políticas.
2. Después de armar el stage, subir `payload.zip` como artefacto. Si los drivers quedan cubiertos, firmar en el **pedido 1** (`payload-zip`) los binarios propios, más el `.cat` y la herramienta de setup del gamepad.
3. Recompilar `cluehost-setup` con el payload firmado y firmar el `.exe` de afuera en el **pedido 2** (`setup-exe`). Las dos configuraciones van al portal, con copias en `docs/signpath/`, reemplazando las de Vibepollo.
4. Reusar `.github/actions/signpath-submit-and-wait` y el paso de verificación de firmas, cambiando el sujeto esperado al de SignPath Foundation.
5. Probar primero con `test-signing`.
6. **Quitar:** el paso de `signtool` con el PFX autofirmado. Los secretos del PFX se borran recién después de un release que ya no los necesite.

**En el instalador:**

1. `drivers\signers.txt` va a mostrar `SignPath Foundation` y no autofirmado, así que el switch **Virtual gamepad** con consentimiento deja de mostrarse.
2. Confianza: solo el certificado hoja exacto en `TrustedPublisher`, nada en `Root`. El `install.ps1` del paquete VHF ya acepta ese camino (exige el sujeto `SignPath Foundation` en los dos archivos), así que no hay que parchearlo. El certificado autofirmado sí lo exige, porque el script solo acepta consentimiento para el thumbprint de Nonary Nightly (`docs/clue/installer.md` en #6).
3. **Limpieza:** en una actualización, sacar el certificado autofirmado de ClueHost de `Root` y `TrustedPublisher` donde lo haya agregado nuestra instalación. Ya existe el registro `HKLM\SOFTWARE\ClueHost\Certificates` para no tocar lo que había antes.
4. El certificado de SignPath Foundation en `TrustedPublisher` puede haberlo puesto Vibepollo. Al desinstalar, se respeta la misma nota y no se saca si ya estaba.
5. **Quitar:** `--trust-gamepad-certificate` y la pantalla de confianza. Conviene dejarlos aceptados y sin efecto por un release, para no romper scripts.

**Si SignPath no permite firmar los catálogos de terceros:** el instalador y los binarios se firman con SignPath y los drivers siguen como hoy, con el autofirmado de ClueHost y el de la pantalla virtual. SmartScreen mejora, pero el consentimiento del gamepad sigue.

## 8. Riesgos

- **Rechazo por reputación:** es el riesgo más probable al principio, y la fundación no da números. Mitigación: postularse después de `0.1.0`, con datos de descargas.
- **Los catálogos de terceros:** si se firman sin permiso, la fundación puede revocar el certificado, incluso hacia atrás, y eso afectaría a todos los usuarios. No firmar los catálogos sin una respuesta escrita.
- **Certificado compartido:** si otro proyecto firma malware, la reputación del publicador puede caer para todos. Y `TrustedPublisher` deja instalar sin aviso los drivers de cualquier proyecto de la fundación.
- **El publicador no dice "ClueHost":** en el aviso de UAC y en las propiedades del archivo, el usuario ve "SignPath Foundation".
- **Aprobación manual:** cada release espera que Daniel apruebe en el portal, y si nadie aprueba, el job vence. El orden importa: primero el payload, después el setup.
- **Metadatos:** un binario que diga `Vibepollo`, o con versiones distintas, hace fallar el pedido.
- **Drivers de kernel futuros:** si el paquete del gamepad vuelve a traer un `.sys`, ni SignPath ni un certificado OV alcanzan; hace falta Partner Center con EV.
- **Los términos cambian:** parte de los términos está marcada como borrador, y la fundación puede pedir prácticas nuevas, como SBOM.

## Anexo A. Borrador de la política de firma para el README

Va en `README.md` (sección propia, enlazada desde la página de descargas o del release). La frase de crédito y los tres elementos son los que piden los términos.

```markdown
### Code signing policy

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

ClueHost is a fork of [Vibepollo](https://github.com/Nonary/Vibepollo). Only binaries built from this repository by GitHub Actions are signed.
Third-party components shipped in the installer keep their publishers' signatures and are not re-signed.

- **Committers and reviewers:** [DanielD2G](https://github.com/DanielD2G)
- **Approvers:** [DanielD2G](https://github.com/DanielD2G)

Every change from outside contributors is reviewed before merging, and every release signing request is approved by hand.

**Privacy:** ClueHost will not transfer any information to other networked systems unless specifically requested by the user or the operator,
such as streaming to a paired Clue device. It sends no telemetry.
SignPath receives only the build artifacts and the GitHub build metadata it needs to sign a release.
```

Antes de publicarlo, Daniel confirma la frase de privacidad: que el host no hace nada en red por su cuenta (por ejemplo, buscar actualizaciones).

## Anexo B. Respuestas para el formulario

Los datos marcados **[PENDIENTE: Daniel]** son los que solo él conoce o decide. No se envió nada.

| Campo | Respuesta propuesta |
| --- | --- |
| Project Name | ClueHost |
| Repository URL | https://github.com/DanielD2G/ClueHost |
| Homepage URL | https://github.com/DanielD2G/ClueHost **[PENDIENTE: Daniel, si hay un sitio]** |
| Download URL | https://github.com/DanielD2G/ClueHost/releases (la página tiene que mencionar SignPath Foundation) |
| Privacy Policy URL | El enlace a la sección "Code signing policy" del README (no recolectamos datos) |
| Wikipedia URL | (vacío) |
| Tagline | Windows game streaming host for the Clue Android client. |
| Category | **[PENDIENTE: Daniel]** (la opción más cercana de la lista, por ejemplo Games o Utilities) |
| Description | ClueHost is a GPL-3.0 game streaming host for Windows. It is a GitHub fork of Vibepollo (Apollo/Sunshine), which is signed through SignPath Foundation, and it pairs with the open-source Clue Android client (github.com/DanielD2G/Clue). It installs a service, a desktop app, a virtual display driver and a user-mode (UMDF) virtual gamepad driver. Releases are built on GitHub-hosted runners. |
| Reputation | **[PENDIENTE: Daniel]** Enlaces a las descargas del release (`gh api repos/DanielD2G/ClueHost/releases`), estrellas e insights de GitHub, menciones en foros o redes, usuarios de Clue. |
| Maintainer Type | **[PENDIENTE: Daniel]** (individual) |
| Build System | GitHub Actions |
| First/Last Name, Email | **[PENDIENTE: Daniel]** |
| Company Name | (vacío, o **[PENDIENTE: Daniel]**) |
| Primary Discovery Channel | **[PENDIENTE: Daniel]** (por ejemplo "Vibepollo's README") |
| Checkboxes | Los acepta Daniel después de leer el código de conducta y los términos. |

**La pregunta a SignPath** sobre los drivers. Si el formulario no tiene un campo libre, va al final de la descripción o en un email después de la aprobación:

> Our installer bundles the virtual gamepad driver from Nonary/libvirtualgamepad (MIT). Its producer publishes the driver package unsigned on purpose, so that downstream packagers sign the catalog, and Vibepollo signs it through its SignPath Foundation project. May ClueHost sign that driver's catalog (.cat) and its device setup tool with its own project, or should we build the driver package from source in our CI first? The same question applies to the virtual display driver catalog from libvirtualdisplay. The driver DLLs themselves would stay unsigned and byte-for-byte unchanged.

## Pasos para Daniel

1. Publicar `0.1.0` con el certificado autofirmado, como está decidido.
2. Activar MFA en GitHub, si no está, y usarla también en SignPath.
3. Decidir si se aprueba un PR de código que ponga `ProductName = ClueHost` en todos los binarios y versión en los binarios Rust.
4. Revisar y publicar la política del anexo A en el README.
5. Cuando haya uso visible, completar los pendientes del anexo B y enviar el formulario en <https://signpath.org/apply>, con la pregunta sobre los drivers.
6. Con la respuesta: si aprueban, encargar el PR de CI y del instalador de la sección 7. Si los drivers no entran, decidir entre compilar el gamepad en nuestro CI o dejar los drivers con el autofirmado.
