# Browser themes

ChezCat includes **100 built-in appearance presets**. The default is **79 · Midnight String Lights**, with a plain graphite homepage, rounded smoked tabs, a strand of multicolor lights that hangs behind the tabs, and a small single-tail cat silhouette. The homepage has no perimeter lights or playing-cat scene.

Themes coordinate the native browser controls and the trusted ChezCat start page. They do not recolor third-party webpage content. Theme selection, favorites, and the decoration preference are stored in the local profile. Decorations are static first-party illustrations, with no animation, online asset requests, or external rendering library.

## Choosing a theme

Use the theme catalog in Settings to browse or search by name, family, or ID. Preview a theme before applying it, and mark favorites for quick access. The decoration preference controls optional lights, seasonal details, and cat companions while preserving the selected palette.

Six themes have string lights: 77, 78, 79, 80, 82 and 99. Their strand hangs behind the tabs, with bulbs before the first tab, between tabs and across the free part of the tab strip; no bulb covers a tab label or a control. While one of these themes is previewed and the decoration preference is on, the catalog shows a dimmer for the lights, from 0 to 100 percent in steps of 20. The standard level is 60 percent, and the level is saved with Apply.

Stable numeric IDs are used in saved profiles. An absent or unknown theme ID resolves to **79**. Existing IDs are never repurposed for another theme.

## Color roles

Each preset defines separate page, chrome, and input colors. The native palette also includes muted text, borders, selected controls, hover and pressed states, error text, and accents. Separate foreground tokens are available for the page, fields, and filled accent controls.

The generator derives interaction colors from the preset's base palette. It keeps ordinary text at a contrast ratio of at least **4.5:1** against its solid surfaces and control borders at least **3:1** against their adjacent native surfaces. These checks apply to the generated color pairs. They do not certify every rendered pixel: translucent artwork, image composition, focus geometry, and actual platform output still require visual review. Text fields remain opaque, and decorative art belongs outside the content and navigation safe areas.

## Static artwork

Backgrounds use first-party procedural compositions: arcs, gradients, landscape silhouettes, material suggestions, geometric accents, seasonal details, and small cat illustrations. Light presets use short fixed bulb palettes. Cat companions have one tail and occupy an edge of the start page; they do not replace the ChezCat logo. Artwork must stay clear of the address field, tab labels, window controls, welcome text, search field, and links.

The packaged start page loads the checked-in SVG files in `pages/theme-assets/` through the normal local CSS image loader. The default uses a small 144×144 transparent companion at its natural size, keeping the rest of the page a solid color. Other presets retain their full scenes. The release bundle includes these files. The embedded `about:home` fallback has no local file root and deliberately keeps the selected palette without requesting artwork; normal packaged startup opens `pages/start.html` with its local resource boundary.

## Maintaining the registry

The canonical preset data is [`data/themes/catalog.json`](../data/themes/catalog.json). It contains product names, stable IDs, base colors, tab styles, and concise artwork descriptors. The browser consumes typed constants from [`src/themes.rs`](../src/themes.rs) and the generated [`src/themes_data.rs`](../src/themes_data.rs), so loading a theme does not require parsing JSON.

After editing the catalog, regenerate the Rust data with Python's standard library:

```sh
python tools/generate_themes.py
```

Check that committed generated data matches its source without writing files:

```sh
python tools/generate_themes.py --check
```

Python is an optional maintainer tool, not a build-time or runtime dependency. No third-party Rust crates or web libraries are required for the registry.

The scene recipes in `src/theme_art.rs` are also the source for the bundled SVG artwork. After changing a palette or scene recipe, explicitly regenerate the assets through the existing renderer test:

```sh
CHEZCAT_THEME_ART_EXPORT=pages/theme-assets cargo test theme_art::tests::all_theme_art_is_passive_bounded_and_decodes_in_the_first_party_renderer -- --exact
```

Without that environment variable, the test only validates that all 100 committed SVG assets exactly match the recipes and that the previews decode through ChezCat's own image renderer. Artwork regeneration is a maintainer action, not a runtime file write.

The focused Rust tests cover all 100 IDs, name uniqueness, unknown-ID fallback, the default preset and its light/cat metadata, bounded decoration palettes, and readable foregrounds across native interaction states. Run them through the project's normal authorized test workflow with the `themes::tests` filter.

## Preset catalog

| ID | Theme | Family | Mode |
| --- | --- | --- | --- |
| 01 | Midnight Atelier | Dark signatures | Dark |
| 02 | Obsidian Mint | Dark signatures | Dark |
| 03 | Deep Ocean | Dark signatures | Dark |
| 04 | Violet Ink | Dark signatures | Dark |
| 05 | Nordic Graphite | Dark signatures | Dark |
| 06 | Carbon Copper | Dark signatures | Dark |
| 07 | Porcelain | Light foundations | Light |
| 08 | Warm Linen | Light foundations | Light |
| 09 | Glacier | Light foundations | Light |
| 10 | Celadon | Light foundations | Light |
| 11 | Sandstone | Light foundations | Light |
| 12 | Lavender Fog | Light foundations | Light |
| 13 | Aurora Glass | Glass and luminous surfaces | Dark |
| 14 | Midnight Sapphire | Glass and luminous surfaces | Dark |
| 15 | Iridescent Pearl | Glass and luminous surfaces | Light |
| 16 | Smoked Chrome | Glass and luminous surfaces | Dark |
| 17 | Jade Glass | Glass and luminous surfaces | Dark |
| 18 | Liquid Slate | Glass and luminous surfaces | Dark |
| 19 | Black Marble | Material studies | Dark |
| 20 | Espresso Brass | Material studies | Dark |
| 21 | Walnut Study | Material studies | Light |
| 22 | Slate and Copper | Material studies | Dark |
| 23 | Terracotta Studio | Material studies | Light |
| 24 | Moonstone | Material studies | Light |
| 25 | Alpine Dusk | Atmospheric landscapes | Dark |
| 26 | Ocean Afterlight | Atmospheric landscapes | Dark |
| 27 | Forest Canopy | Atmospheric landscapes | Dark |
| 28 | Desert Night | Atmospheric landscapes | Dark |
| 29 | Lunar Horizon | Atmospheric landscapes | Dark |
| 30 | Sakura Morning | Atmospheric landscapes | Light |
| 31 | Cobalt Editorial | Bold graphic directions | Light |
| 32 | Signal Noir | Bold graphic directions | Dark |
| 33 | Amber Terminal | Bold graphic directions | Dark |
| 34 | Aubergine Gallery | Bold graphic directions | Dark |
| 35 | Vermilion Studio | Bold graphic directions | Light |
| 36 | Primary Play | Bold graphic directions | Light |
| 37 | Graphite Eclipse | Graphite refinements | Dark |
| 38 | Graphite Horizon | Graphite refinements | Dark |
| 39 | Graphite Crescent | Graphite refinements | Dark |
| 40 | Graphite Atmosphere | Graphite refinements | Dark |
| 41 | Lunar Eclipse | Lunar refinements | Dark |
| 42 | Lunar Horizon II | Lunar refinements | Dark |
| 43 | Lunar Crescent | Lunar refinements | Dark |
| 44 | Lunar Atmosphere | Lunar refinements | Dark |
| 45 | Graphite Orbit | Graphite and cosmic signatures | Dark |
| 46 | Eclipse Halo | Graphite and cosmic signatures | Dark |
| 47 | Cinder Moon | Graphite and cosmic signatures | Dark |
| 48 | Polar Starlight | Graphite and cosmic signatures | Dark |
| 49 | Spectral Horizon | Graphite and cosmic signatures | Dark |
| 50 | Bronze Meridian | Graphite and cosmic signatures | Dark |
| 51 | Ink Supernova | Graphite and cosmic signatures | Dark |
| 52 | Ashen Equinox | Graphite and cosmic signatures | Dark |
| 53 | Rainforest Window | Nature and landscapes | Dark |
| 54 | Coastal Fog | Nature and landscapes | Light |
| 55 | Canyon Ember | Nature and landscapes | Dark |
| 56 | Highland Heather | Nature and landscapes | Dark |
| 57 | Tidal Estuary | Nature and landscapes | Light |
| 58 | Autumn Lake | Nature and landscapes | Dark |
| 59 | Monsoon Slate | Nature and landscapes | Dark |
| 60 | Snowfield Dawn | Nature and landscapes | Light |
| 61 | Chalk & Ink | Light, material, and color studies | Light |
| 62 | Champagne Foil | Light, material, and color studies | Light |
| 63 | Opal Graphite | Light, material, and color studies | Dark |
| 64 | Ochre Porcelain | Light, material, and color studies | Light |
| 65 | Blue Hour Aluminum | Light, material, and color studies | Light |
| 66 | Plum Ceramic | Light, material, and color studies | Dark |
| 67 | Rose Quartz | Light, material, and color studies | Light |
| 68 | Petrol Satin | Light, material, and color studies | Dark |
| 69 | Bauhaus Orbit | Expressive graphic design | Light |
| 70 | Electric Tangerine | Expressive graphic design | Dark |
| 71 | Blueprint Night | Expressive graphic design | Dark |
| 72 | Coral Current | Expressive graphic design | Light |
| 73 | Ultraviolet Ink | Expressive graphic design | Dark |
| 74 | Racing Stripe | Expressive graphic design | Dark |
| 75 | Duotone Azure | Expressive graphic design | Light |
| 76 | Mint Circuit | Expressive graphic design | Dark |
| 77 | Christmas Hearth | Christmas and winter | Dark |
| 78 | Frosted Noel | Christmas and winter | Light |
| 79 | Midnight String Lights | Christmas and winter | Dark |
| 80 | Evergreen Workshop | Christmas and winter | Dark |
| 81 | Snowglobe Moon | Christmas and winter | Dark |
| 82 | Cranberry Ribbon | Christmas and winter | Dark |
| 83 | Nordic Candlelight | Christmas and winter | Light |
| 84 | Winter Aurora | Christmas and winter | Dark |
| 85 | Harvest Hearth | Seasons and holidays | Dark |
| 86 | Halloween Mischief | Seasons and holidays | Dark |
| 87 | Spring Conservatory | Seasons and holidays | Light |
| 88 | Summer Solstice | Seasons and holidays | Light |
| 89 | Rainy April | Seasons and holidays | Dark |
| 90 | Firefly Evening | Seasons and holidays | Dark |
| 91 | Lunar New Year | Seasons and holidays | Dark |
| 92 | New Year Stardust | Seasons and holidays | Dark |
| 93 | Window Seat Tabby | Cat companions | Light |
| 94 | Midnight Tuxedo | Cat companions | Dark |
| 95 | Orbit Kitten | Cat companions | Dark |
| 96 | Ginger Desk | Cat companions | Light |
| 97 | Silver Paws | Cat companions | Dark |
| 98 | Catnap Garden | Cat companions | Light |
| 99 | Festive Cord Chase | Cat companions | Light |
| 100 | ChezCat Companion | Cat companions | Dark |
