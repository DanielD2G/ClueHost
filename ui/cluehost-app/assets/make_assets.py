"""Genera los recursos de la app nativa que no se escriben a mano.

- icons/*.svg: Material Symbols rellenos (Apache-2.0), con los trazos exactos que trae
  inline el mockup `mockups/cluehost-app/option-2-momento.html`.
- bg/rest.png y bg/stage.png: el glow radial #1C3550 sobre el fondo #0B0F14, horneado
  porque GPUI no tiene degradado radial. Se dibujan estirados (ObjectFit::Fill), así que
  el degradado se define relativo al tamaño, como en el CSS del mockup.

Uso (desde la raíz del repo):  python3 ui/cluehost-app/assets/make_assets.py
Solo usa la biblioteca estándar (PNG escrito a mano con zlib + struct).
"""

import math
import os
import random
import struct
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))

ICONS = {
    "link": "M11 17H7q-2.075 0-3.537-1.463T2 12t1.463-3.537T7 7h4v2H7q-1.25 0-2.125.875T4 12t.875 2.125T7 15h4zm-3-4v-2h8v2zm5 4v-2h4q1.25 0 2.125-.875T20 12t-.875-2.125T17 9h-4V7h4q2.075 0 3.538 1.463T22 12t-1.463 3.538T17 17z",
    "apps": "M4.588 19.413Q4 18.825 4 18t.588-1.412T6 16t1.413.588T8 18t-.587 1.413T6 20t-1.412-.587m6 0Q10 18.825 10 18t.588-1.412T12 16t1.413.588T14 18t-.587 1.413T12 20t-1.412-.587m6 0Q16 18.825 16 18t.588-1.412T18 16t1.413.588T20 18t-.587 1.413T18 20t-1.412-.587m-12-6Q4 12.825 4 12t.588-1.412T6 10t1.413.588T8 12t-.587 1.413T6 14t-1.412-.587m6 0Q10 12.825 10 12t.588-1.412T12 10t1.413.588T14 12t-.587 1.413T12 14t-1.412-.587m6 0Q16 12.825 16 12t.588-1.412T18 10t1.413.588T20 12t-.587 1.413T18 14t-1.412-.587m-12-6Q4 6.825 4 6t.588-1.412T6 4t1.413.588T8 6t-.587 1.413T6 8t-1.412-.587m6 0Q10 6.825 10 6t.588-1.412T12 4t1.413.588T14 6t-.587 1.413T12 8t-1.412-.587m6 0Q16 6.825 16 6t.588-1.412T18 4t1.413.588T20 6t-.587 1.413T18 8t-1.412-.587",
    "videocam": "M4 20q-.825 0-1.412-.587T2 18V6q0-.825.588-1.412T4 4h12q.825 0 1.413.588T18 6v4.5l4-4v11l-4-4V18q0 .825-.587 1.413T16 20z",
    "monitor": "M6 21v-2l1-1H4q-.825 0-1.412-.587T2 16V5q0-.825.588-1.412T4 3h16q.825 0 1.413.588T22 5v11q0 .825-.587 1.413T20 18h-3l1 1v2z",
    "esports": "M4.55 19q-1.275 0-1.975-.888T2.05 15.950l1.05-7.5q.225-1.5 1.338-2.475T7.05 5h9.9q1.5 0 2.613.975T20.9 8.45l1.05 7.5q.175 1.275-.525 2.163T19.45 19q-.525 0-.975-.187t-.825-.563L15.4 16H8.6l-2.25 2.25q-.375.375-.825.563T4.55 19m13.163-6.288Q18 12.425 18 12t-.288-.712T17 11t-.712.288T16 12t.288.713T17 13t.713-.288m-2-3Q16 9.426 16 9t-.288-.712T15 8t-.712.288T14 9t.288.713T15 10t.713-.288M7.75 13h1.5v-1.75H11v-1.5H9.25V8h-1.5v1.75H6v1.5h1.75z",
    "volume": "M14 20.725v-2.05q2.25-.65 3.625-2.5t1.375-4.2t-1.375-4.2T14 5.275v-2.05q3.1.7 5.05 3.138T21 11.975t-1.95 5.613T14 20.725M3 15V9h4l5-5v16l-5-5zm11 1V7.950q1.175.55 1.838 1.65T16.5 12q0 1.275-.663 2.363T14 16",
    "tune": "M11 21v-6h2v2h8v2h-8v2zm-8-2v-2h6v2zm4-4v-2H3v-2h4V9h2v6zm4-2v-2h10v2zm4-4V3h2v2h4v2h-4v2zM3 7V5h10v2z",
    "description": "M8 18h8v-2H8zm0-4h8v-2H8zm-2 8q-.825 0-1.412-.587T4 20V4q0-.825.588-1.412T6 2h8l6 6v12q0 .825-.587 1.413T18 22zm7-13h5l-5-5z",
    "build": "m17.15 20.7l-6.05-6.1q-.5.2-1.012.3T9 15q-2.5 0-4.250-1.75T3 9q0-.9.25-1.712t.7-1.538L7.6 9.4l1.8-1.8l-3.65-3.65q.725-.45 1.538-.7T9 3q2.5 0 4.25 1.75T15 9q0 .575-.1 1.088t-.3 1.012l6.1 6.05q.3.3.3.725t-.3.725l-2.1 2.1q-.3.3-.725.3t-.725-.3",
    "more": "M6 14q-.825 0-1.412-.587T4 12t.588-1.412T6 10t1.413.588T8 12t-.587 1.413T6 14m6 0q-.825 0-1.412-.587T10 12t.588-1.412T12 10t1.413.588T14 12t-.587 1.413T12 14m6 0q-.825 0-1.412-.587T16 12t.588-1.412T18 10t1.413.588T20 12t-.587 1.413T18 14",
    "warning": "M1 21L12 2l11 19zm11.713-3.287Q13 17.425 13 17t-.288-.712T12 16t-.712.288T11 17t.288.713T12 18t.713-.288M11 15h2v-5h-2z",
    "check": "m10.6 16.6l7.05-7.05l-1.4-1.4l-5.65 5.65l-2.85-2.85l-1.4 1.4zM12 22q-2.075 0-3.9-.788t-3.175-2.137T2.788 15.9T2 12t.788-3.9t2.137-3.175T8.1 2.788T12 2t3.9.788t3.175 2.137T21.213 8.1T22 12t-.788 3.9t-2.137 3.175t-3.175 2.138T12 22",
    "tablet": "M5 23q-.825 0-1.412-.587T3 21V3q0-.825.588-1.412T5 1h14q.825 0 1.413.588T21 3v18q0 .825-.587 1.413T19 23zm5-3h4v-1h-4zm-5-4h14V6H5z",
    "edit": "M3 21v-4.25L16.2 3.575q.3-.275.663-.425t.762-.15t.775.15t.65.45L20.425 5q.3.275.438.65T21 6.4q0 .4-.137.763t-.438.662L7.25 21zM17.6 7.8L19 6.4L17.6 5l-1.4 1.4z",
    "linkoff": "m19.25 16.45l-1.5-1.55q1-.275 1.625-1.063T20 12q0-1.25-.875-2.125T17 9h-4V7h4q2.075 0 3.538 1.463T22 12q0 1.425-.737 2.625T19.25 16.45M15.85 13l-2-2H16v2zm3.95 9.6L1.4 4.2l1.4-1.4l18.4 18.4zM11 17H7q-2.075 0-3.537-1.463T2 12q0-1.725 1.050-3.075t2.7-1.775L7.6 9H7q-1.25 0-2.125.875T4 12t.875 2.125T7 15h4zm-3-4v-2h1.625l1.975 2z",
    "cloudoff": "M19.8 22.6L17.15 20H6.5q-2.3 0-3.9-1.6T1 14.5q0-1.925 1.188-3.425T5.25 9.15q.075-.2.15-.387t.15-.413L1.4 4.2l1.4-1.4l18.4 18.4zm1.8-3.850L8.05 5.225q.875-.6 1.863-.912T12 4q2.925 0 4.963 2.038T19 11q1.725.2 2.863 1.488T23 15.5q0 .975-.375 1.813T21.6 18.75",
    # Botones de la ventana (título propio). "restore" no viene en Material Symbols con
    # este trazo: son dos cuadrados de 2 px dibujados a mano en la misma grilla de 24.
    "minimize": "M5 13v-2h14v2z",
    "maximize": "M5 21q-.825 0-1.412-.587T3 19V5q0-.825.588-1.412T5 3h14q.825 0 1.413.588T21 5v14q0 .825-.587 1.413T19 21zm0-2h14V5H5z",
    "restore": "M7 5V3h14v14h-2V5zM3 21V7h14v14zm2-2h10V9H5z",
    # Abre una lista (selector de los ajustes).
    "expand": "M12 15.4l-6-6L7.4 8l4.6 4.6L16.6 8L18 9.4z",
    "close": "M6.4 19L5 17.6l5.6-5.6L5 6.4L6.4 5l5.6 5.6L17.6 5L19 6.4L13.4 12l5.6 5.6l-1.4 1.4l-5.6-5.6z",
    # Página Apps: menú de fila (subir, bajar, borrar) y portada que falta.
    "arrowup": "M11 20V7.825l-5.6 5.6L4 12l8-8l8 8l-1.4 1.425l-5.6-5.6V20z",
    "arrowdown": "M11 4v12.175l-5.6-5.6L4 12l8 8l8-8l-1.4-1.425l-5.6 5.6V4z",
    "delete": "M7 21q-.825 0-1.412-.587T5 19V6H4V4h5V3h6v1h5v2h-1v13q0 .825-.587 1.413T17 21zm2-4h2V8H9zm4 0h2V8h-2z",
    "image": "M5 21q-.825 0-1.412-.587T3 19V5q0-.825.588-1.412T5 3h14q.825 0 1.413.588T21 5v14q0 .825-.587 1.413T19 21zm1-4h12l-3.75-5l-3 4L9 13z",
}

BG = (0x0B, 0x0F, 0x14)
GLOW = (0x1C, 0x35, 0x50)


def write_png(path, w, h, pixel):
    rng = random.Random(7)  # tramado fijo: el PNG sale igual en cada corrida
    raw = bytearray()
    for y in range(h):
        raw.append(0)  # filtro "none"
        for x in range(w):
            for c in pixel(x, y):
                # Tramado de ±0.5 para que el degradado oscuro no haga escalones.
                raw.append(max(0, min(255, int(c + rng.random()))))
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(bytes(raw), 9))
    png += chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(png)


def over(a):
    """El glow con alfa `a` sobre el fondo (degradado CSS a transparente: color fijo, alfa lineal)."""
    return [b * (1 - a) + g * a for b, g in zip(BG, GLOW)]


def rest(w, h):
    # .content: radial-gradient(ellipse 90% 90% at 25% 30%, rgba(28,53,80,.75), transparent 70%)
    cx, cy, rx, ry = 0.25 * w, 0.30 * h, 0.9 * w, 0.9 * h
    def px(x, y):
        t = math.hypot((x + 0.5 - cx) / rx, (y + 0.5 - cy) / ry)
        return over(max(0.0, 0.75 * (1 - t / 0.70)))
    return px


def stage(w, h):
    # .stage: radial-gradient(circle at 50% 44%, #1C3550 0%, rgba(28,53,80,.35) 34%, transparent 62%)
    cx, cy = 0.5 * w, 0.44 * h
    r = max(math.hypot(cx - ex, cy - ey) for ex in (0, w) for ey in (0, h))  # farthest-corner
    def px(x, y):
        t = math.hypot(x + 0.5 - cx, y + 0.5 - cy) / r
        if t < 0.34:
            a = 1 - (1 - 0.35) * t / 0.34
        elif t < 0.62:
            a = 0.35 * (1 - (t - 0.34) / 0.28)
        else:
            a = 0.0
        return over(a)
    return px


def main():
    os.makedirs(os.path.join(HERE, "icons"), exist_ok=True)
    for name, d in ICONS.items():
        svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="{d}"/></svg>\n'
        with open(os.path.join(HERE, "icons", f"{name}.svg"), "w", newline="\n") as f:
            f.write(svg)
    os.makedirs(os.path.join(HERE, "bg"), exist_ok=True)
    # Tamaños del mockup: contenido 752x640 (ventana 1000x688 menos nav 248 y pie 48); escena 1000x688.
    write_png(os.path.join(HERE, "bg", "rest.png"), 752, 640, rest(752, 640))
    write_png(os.path.join(HERE, "bg", "stage.png"), 1000, 688, stage(1000, 688))


if __name__ == "__main__":
    main()
