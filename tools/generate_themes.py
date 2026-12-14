#!/usr/bin/env python3
"""Generate the first-party Rust theme registry using Python's standard library.

The browser reads only the checked-in Rust constants. This tool is an offline
maintainer aid and is not a build-time or runtime dependency.
"""

import argparse
import json
from pathlib import Path
import re
import sys


ROOT = Path(__file__).resolve().parent.parent
CATALOG = ROOT / "data" / "themes" / "catalog.json"
OUTPUT = ROOT / "src" / "themes_data.rs"
EXPECTED_COUNT = 100
DEFAULT_ID = 79

TAB_STYLES = {
    "rounded-inset": "RoundedInset",
    "rounded-smoked": "RoundedSmoked",
    "rounded-floating": "RoundedFloating",
    "rounded-outlined": "RoundedOutlined",
    "squared-editorial": "SquaredEditorial",
    "square-keyline": "SquareKeyline",
}
BACKGROUNDS = {
    "solid": "Solid",
    "soft-gradient": "SoftGradient",
    "abstract-arc": "AbstractArc",
    "abstract-light": "AbstractLight",
    "subtle-material": "SubtleMaterial",
    "material": "Material",
    "scenic": "Scenic",
    "celestial": "Celestial",
    "geometric": "Geometric",
    "seasonal": "Seasonal",
    "companion": "Companion",
}
LIGHTS = {"none": "None", "warm": "Warm", "multicolor": "Multicolor", "frosted": "Frosted"}
COMPANIONS = {name.lower(): name for name in ("None", "Tabby", "Tuxedo", "Ginger", "Silver", "Calico", "Black")}
SEASONS = {
    "none": "None", "pine": "Pine", "snow": "Snow", "ribbon": "Ribbon",
    "candle": "Candle", "aurora": "Aurora", "autumn-leaves": "AutumnLeaves",
    "pumpkin": "Pumpkin", "blossom": "Blossom", "sunshine": "Sunshine",
    "rain": "Rain", "fireflies": "Fireflies", "lanterns": "Lanterns", "confetti": "Confetti",
}
BASE_COLORS = ("page", "chrome", "field", "text", "muted", "accent", "chrome_text", "field_text", "accent_text")


def color(value):
    if not isinstance(value, str) or not re.fullmatch(r"#[0-9A-Fa-f]{6}", value):
        raise ValueError(f"Expected a six-digit RGB color, got {value!r}")
    return int(value[1:], 16)


def mix(a, b, amount):
    """Interpolate RGB channels using a bounded integer thousandth weight."""
    if not 0 <= amount <= 1000:
        raise ValueError("Color weight is outside 0..1000")
    result = 0
    for shift in (16, 8, 0):
        left, right = (a >> shift) & 255, (b >> shift) & 255
        channel = (left * (1000 - amount) + right * amount + 500) // 1000
        result |= channel << shift
    return result


def luminance(value):
    def linear(channel):
        channel /= 255.0
        return channel / 12.92 if channel <= 0.04045 else ((channel + 0.055) / 1.055) ** 2.4
    return sum(weight * linear((value >> shift) & 255)
               for weight, shift in ((0.2126, 16), (0.7152, 8), (0.0722, 0)))


def contrast(a, b):
    light, dark = sorted((luminance(a), luminance(b)), reverse=True)
    return (light + 0.05) / (dark + 0.05)


def readable(candidate, backgrounds, minimum=4.6):
    """Keep the base hue, moving toward the nearest readable black/white end."""
    if all(contrast(candidate, bg) >= minimum for bg in backgrounds):
        return candidate
    solutions = []
    for target in (0x000000, 0xFFFFFF):
        for amount in range(1, 1001):
            adjusted = mix(candidate, target, amount)
            if all(contrast(adjusted, bg) >= minimum for bg in backgrounds):
                solutions.append((amount, adjusted))
                break
    if not solutions:
        raise ValueError("No readable foreground exists across the supplied surfaces")
    return min(solutions)[1]


def state_surface(base, towards, amount, foreground):
    """Create a visible interaction state without making its text unreadable."""
    for weight in range(amount, -1, -1):
        candidate = mix(base, towards, weight)
        if contrast(candidate, foreground) >= 4.6:
            return candidate
    return base


def derive_palette(base):
    c = {name: color(base[name]) for name in BASE_COLORS}
    panel_alt = mix(c["field"], c["page"], 300)
    body = readable(c["text"], [c["page"], c["field"], panel_alt])
    selected = state_surface(c["field"], c["accent"], 120, body)
    surfaces = [c["page"], c["field"], panel_alt, selected]
    body = readable(body, surfaces)
    accent = readable(c["accent"], surfaces)
    chrome_text = readable(c["chrome_text"], [c["chrome"]])
    chrome_hover = state_surface(c["chrome"], chrome_text, 65, chrome_text)
    chrome_pressed = state_surface(c["chrome"], chrome_text, 105, chrome_text)
    chrome_surfaces = [c["chrome"], chrome_hover, chrome_pressed]
    chrome_text = readable(chrome_text, chrome_surfaces)
    error_base = 0xFF9B9B if luminance(c["page"]) < 0.2 else 0xA53C46
    roles = {
        "background": c["page"],
        "panel": c["field"],
        "panel_alt": panel_alt,
        "foreground": body,
        "muted": readable(c["muted"], surfaces),
        "border": readable(mix(c["page"], body, 280), surfaces[:3], 3.1),
        "accent": accent,
        "selected": selected,
        "error": readable(error_base, surfaces),
        "chrome": c["chrome"],
        "chrome_text": chrome_text,
        "chrome_muted": readable(mix(c["chrome"], chrome_text, 620), chrome_surfaces),
        "chrome_hover": chrome_hover,
        "chrome_pressed": chrome_pressed,
        "chrome_border": readable(mix(c["chrome"], chrome_text, 280), chrome_surfaces, 3.1),
        "chrome_accent": readable(c["accent"], chrome_surfaces),
    }
    text_roles = {
        "page_text": readable(c["text"], [c["page"]]),
        "field_text": readable(c["field_text"], [c["field"], panel_alt]),
        "accent_text": readable(c["accent_text"], [accent], 4.5),
    }
    return roles, text_roles


def rust_string(value):
    if not isinstance(value, str) or any(ord(character) < 32 for character in value):
        raise ValueError("Catalog text must be a single printable string")
    return json.dumps(value, ensure_ascii=False)


def load_catalog():
    catalog = json.loads(CATALOG.read_text(encoding="utf-8"))
    if catalog.get("schema_version") != 1 or catalog.get("default_theme_id") != DEFAULT_ID:
        raise ValueError("Unexpected catalog schema or default theme")
    themes = catalog["themes"]
    if len(themes) != EXPECTED_COUNT or [item["id"] for item in themes] != list(range(1, EXPECTED_COUNT + 1)):
        raise ValueError("Theme IDs must be the stable sequential range 1..100")
    if len({item["name"].casefold() for item in themes}) != EXPECTED_COUNT:
        raise ValueError("Theme names must be unique")
    for item in themes:
        if item["mode"] not in ("dark", "light"):
            raise ValueError(f"Invalid theme mode for {item['id']}")
        if set(item["palette"]) != set(BASE_COLORS):
            raise ValueError(f"Incomplete base palette for {item['id']}")
        for key in ("name", "family", "background_description", "decoration_description"):
            if not item[key].strip():
                raise ValueError(f"Empty {key} for {item['id']}")
            rust_string(item[key])
        TAB_STYLES[item["tab_style"]]
        BACKGROUNDS[item["background_kind"]]
        decoration = item["decoration"]
        LIGHTS[decoration["lights"]]
        COMPANIONS[decoration["companion"]]
        SEASONS[decoration["seasonal"]]
    return themes


def generate(themes):
    lines = [
        "// Generated by tools/generate_themes.py from data/themes/catalog.json.",
        "// Edit the catalog and regenerate; no runtime parser or dependency is required.",
        "",
        "/// The stable built-in theme catalog, ordered by persistent ID.",
        "pub static ALL: &[Theme] = &[",
    ]
    for item in themes:
        roles, text_roles = derive_palette(item["palette"])
        decoration = item["decoration"]
        lines.extend([
            "    Theme {",
            f"        id: {item['id']},",
            f"        name: {rust_string(item['name'])},",
            f"        family: {rust_string(item['family'])},",
            f"        dark: {'true' if item['mode'] == 'dark' else 'false'},",
            "        palette: Palette {",
        ])
        lines.extend(f"            {name}: 0x{value:06x}," for name, value in roles.items())
        lines.append("        },")
        lines.extend(f"        {name}: 0x{value:06x}," for name, value in text_roles.items())
        lines.extend([
            f"        tab_style: TabStyle::{TAB_STYLES[item['tab_style']]},",
            f"        background: BackgroundKind::{BACKGROUNDS[item['background_kind']]},",
            f"        background_description: {rust_string(item['background_description'])},",
            f"        decoration_description: {rust_string(item['decoration_description'])},",
            "        decoration: Decoration {",
            f"            lights: LightStyle::{LIGHTS[decoration['lights']]},",
            f"            companion: CompanionKind::{COMPANIONS[decoration['companion']]},",
            f"            seasonal: SeasonalDecoration::{SEASONS[decoration['seasonal']]},",
            "        },",
            "    },",
        ])
    lines.extend([
        "];",
        "",
    ])
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Verify generated Rust matches the catalog without writing")
    args = parser.parse_args()
    try:
        expected = generate(load_catalog())
        if args.check:
            if not OUTPUT.is_file() or OUTPUT.read_text(encoding="utf-8") != expected:
                print("Theme registry is stale; run python tools/generate_themes.py", file=sys.stderr)
                return 1
            print(f"Theme registry matches all {EXPECTED_COUNT} presets; default ID {DEFAULT_ID}.")
            return 0
        OUTPUT.write_text(expected, encoding="utf-8", newline="\n")
        print(f"Generated {EXPECTED_COUNT} themes in {OUTPUT.relative_to(ROOT)}; default ID {DEFAULT_ID}.")
        return 0
    except (KeyError, TypeError, ValueError, OSError) as error:
        print(f"Theme generation failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
