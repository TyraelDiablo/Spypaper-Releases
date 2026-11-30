"""Yapı işaretleri için Spypaper'ın kendi çizdiği simgeler (32x32 SVG rozet: grup rengi + beyaz şekil).
Minecraft dokuları kullanılmaz; simgeler BlueMap'in web klasörüne (assets/spypaper/) yazılır."""

# grup -> (rozet rengi, 24x24 alanda beyaz şekil; rozetin içine 4px içeriden yerleşir)
ICONS = {
    "village": ("#4caf50", '<path d="M3 11 12 3l9 8v10h-6v-6H9v6H3z"/>'),
    "outpost": ("#6d4c41", '<path d="M6 2h2v20H6z"/><path d="M8 3h11l-3 4 3 4H8z"/>'),
    "mansion": ("#5d4037", '<path d="M1 12 7 6l5 5 5-5 6 6v10H1z"/><path d="M10 16h4v6h-4z" fill="#5d4037"/>'),
    "stronghold": ("#2e7d32", '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="4" fill="#2e7d32"/>'
                              '<circle cx="12" cy="12" r="2"/>'),
    "ancient_city": ("#004d61", '<path d="M3 21V9l3-3 3 3v12zM15 21V9l3-3 3 3v12z"/><path d="M8 13h8v8H8z"/>'
                                '<circle cx="12" cy="7" r="2"/>'),
    "trial": ("#b87333", '<path d="M3 3h18v18H3z"/><path d="M7 7h10v10H7z" fill="#b87333"/><path d="M10 10h4v4h-4z"/>'),
    "monument": ("#00838f", '<path d="M12 2l10 9H2z"/><path d="M4 12h16v9H4z"/><path d="M9 15h6v6H9z" fill="#00838f"/>'),
    "temple": ("#c9a227", '<path d="M12 3 22 21H2z"/><path d="M10 15h4v6h-4z" fill="#c9a227"/>'),
    "ruins": ("#1565c0", '<path d="M3 14h18l-3 6H6z"/><path d="M11 3h2v11h-2z"/><path d="M13 4l6 7h-6z"/>'),
    "mineshaft": ("#757575", '<path d="M4 6c5-4 11-4 16 0l-2 2c-4-3-8-3-12 0z"/><path d="m11 7 2 0 1 15h-4z"/>'),
    "nether": ("#b71c1c", '<path d="M12 2c2 5 7 7 7 13a7 7 0 0 1-14 0c0-3 2-5 3-7 1 3 2 4 4 4-2-4-1-7 0-10z"/>'),
    "end_city": ("#7b1fa2", '<path d="M8 22V8l4-6 4 6v14z"/><path d="M4 22v-8h4v8zM16 22v-8h4v8z"/>'
                            '<path d="M11 11h2v3h-2z" fill="#7b1fa2"/>'),
    "portal": ("#6a1b9a", '<path d="M5 2h14v20H5z"/><path d="M8 5h8v14H8z" fill="#ab47bc"/>'),
    "camp": ("#e65100", '<path d="M12 3 22 20H2z"/><path d="M12 9l4 11H8z" fill="#e65100"/>'),
    "other": ("#546e7a", '<circle cx="12" cy="12" r="6"/>'),
}


def svg(group):
    col, shape = ICONS.get(group, ICONS["other"])
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32">'
            f'<circle cx="16" cy="16" r="15" fill="{col}" stroke="#ffffff" stroke-width="2"/>'
            f'<g transform="translate(6 6) scale(0.8333)" fill="#ffffff">{shape}</g></svg>')


def write_all(folder):
    import os
    os.makedirs(folder, exist_ok=True)
    for g in ICONS:
        with open(os.path.join(folder, f"{g}.svg"), "w", encoding="utf-8") as f:
            f.write(svg(g))
