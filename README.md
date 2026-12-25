<div align="center">

<img src="assets/chezcat-icon.png" width="128" height="128" alt="ChezCat browser icon">

# ChezCat™ Browser

### A web browser built from scratch in Rust.

*ChezCat is an independent browser with its own engine for networking, HTML and
CSS processing, DOM operations, JavaScript execution, layout, rendering, and
selected media decoding. Production builds use no third-party Cargo dependencies.*

[![Published prerelease](https://img.shields.io/static/v1?label=Published&message=0.87.0-alpha.1&color=0e7490&style=flat-square)](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.87.0-alpha.1)
[![Windows x64](https://img.shields.io/static/v1?label=Platform&message=Windows%20x64&color=2563eb&style=flat-square)](docs/BUILDING.md)
[![Production Cargo dependencies](https://img.shields.io/static/v1?label=Production%20Cargo%20dependencies&message=0&color=6d28d9&style=flat-square)](docs/ARCHITECTURE.md)
[![Main source privacy and configuration](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/workflows/offline.yml/badge.svg?branch=main&event=push)](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/workflows/offline.yml)
[![License](https://img.shields.io/static/v1?label=License&message=CSAPUL%201.1&color=64748b&style=flat-square)](LICENSE)

**[📦 Download](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.87.0-alpha.1)** · **[🗺️ Roadmap](docs/ROADMAP.md)** · **[🔨 Build](#build)** · **[🧪 Compatibility](docs/COMPATIBILITY.md)** · **[📖 Documentation](#documentation)**

</div>

---

> [!WARNING]
> **Experimental browser—not yet a daily driver.** Modern websites can render
> incorrectly or fail to interact. Content runs in the browser process with worker
> threads, without an OS renderer sandbox. Passing CI is not a security
> certification or a claim of complete website support.

## Why ChezCat?

ChezCat is a Windows x64 browser built around its **own engine**, rather than an
embedded Chromium, Gecko, WebKit, or external JavaScript/codec runtime.

| 🦀 Original implementation | 🌐 Shared web capabilities | 🔬 Observable progress |
| :--- | :--- | :--- |
| Original Rust with **zero third-party production Cargo dependencies**. | Standards-aligned language, DOM, CSS, and resource behavior—not website-specific replacements. | Real page output, input, and asynchronous behavior, with exact limits and remaining failures recorded. |

Rust's standard library, Windows APIs, reviewed data, assets, and development
tools still have their own roles and licensing obligations. See
[third-party notices](THIRD_PARTY_NOTICES.md).

## What is here

| Area | Current foundation |
| :--- | :--- |
| 🖥️ **Native browser shell** | Tabs, multiple windows, link context actions, address search, address-bar zoom controls, cat-head bookmarks, selectable browser fonts, settings, optional history, downloads, and About/build identity. |
| 🔑 **Local passwords** | A [native password manager](docs/PASSWORDS.md) with encrypted local storage, explicit save/fill, and Windows account verification before revealing or copying saved passwords. |
| 🧩 **Web platform** | Original HTML/DOM, a bounded JavaScript interpreter, events, CSS layout, and software painting. Compatibility is growing through shared fixes. |
| 🔐 **Networking and trust** | Original HTTP(S), TLS/certificate handling, memory-only session cookies, redirects, and explicit resource/CSP boundaries. |
| 🖼️ **Images and fonts** | Original raster decoders, supported GIF/APNG/WebP animation, SVG images and inline SVG, MathML formulas, and TrueType, OpenType, WOFF1 and WOFF2 fonts. The [format matrix](docs/CAPABILITIES.md#image-and-font-formats) records supported families and exclusions. |
| 🎞️ **Selected media** | Original constrained VP8, PCM audio, and Matroska paths with finite playback interfaces—not general streaming or working YouTube playback. |
| 🧪 **Compatibility workloads** | Original regressions plus separate, unmodified legacy and modern framework fixtures. Loading, startup, rendering, input, and async results remain distinct. |

These are **implemented slices, not complete standards support**. The
[capability matrix](docs/CAPABILITIES.md) owns the detailed limits; the
[compatibility report](docs/COMPATIBILITY.md) records measured application outcomes.

---

## Choose your build

| You want… | Start here | What you are getting |
| :--- | :--- | :--- |
| **The latest published prerelease** | [📦 0.87.0-alpha.1](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.87.0-alpha.1) | Windows x64 runtime and matching source ZIPs, with notices, published asset checksums, and build identity. |
| **Newer integrated development** | Public `main` + [build instructions](#build) | Source changes that may not exist in the published executable. Check the current CI result. |
| **Work under review** | [🔎 Open pull requests](https://github.com/c-a-t-f-o-o-d/chezcat-browser/pulls) | Feature-branch work with its own results and remaining checks; not necessarily in `main`. |

> [!IMPORTANT]
> **Named releases follow accepted milestones or a specific release request.**
> Experimental prereleases build and package with tests skipped by default.
> Their manifests state the actual qualification status. The table above
> distinguishes the published download from subsequent development on main.

**[Download ChezCat™ 0.87.0-alpha.1 for Windows x64](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.87.0-alpha.1/ChezCat-windows-x64.zip)**

Extract the full ZIP and start `ChezCat.exe` or `Run.cmd`. This experimental
prerelease adds string lights that hang behind the tabs with a dimmer, lower tab and tool bars,
WOFF2, OpenType and variable web fonts with text shaping and right-to-left text,
broader SVG, MathML formulas, XML documents, Web Crypto, and wider security checks.
It keeps the [100 themes](docs/THEMES.md) of the previous release.

The [release workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/51841027998) built source
`3070b26db92347c771967a28dee7e152aa139ce9` and compared the four downloads with
the packaged bytes. **Tests and runtime qualification were skipped.**

[Release notes](CHANGELOG.md#0870-alpha1) · [All assets](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.87.0-alpha.1) · [Checksums](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.87.0-alpha.1/SHA256SUMS) · [Release record](docs/RELEASING.md#current-verified-release)

Commit-identified development downloads and a possible `dev` channel remain
roadmap items, not advertised delivery options. The CI badge reports source
privacy and configuration checks on the latest trusted push to main.

## Development highlights

**The HTML/XHTML document foundation is the current priority.** Integrated source
includes native document and node records, shared text decoding, exact UTF-16
handling in supported DOM operations, and parser and fragment improvements.
The [capability matrix](docs/CAPABILITIES.md) records the supported subsets and
remaining limitations.

*Published baseline: `0.87.0-alpha.1` · tagged source `3070b26db92347c771967a28dee7e152aa139ce9`.
The highlights below describe current integrated source, which may advance
between releases. The [changelog](CHANGELOG.md) identifies changes since the
published download.*

Current source keeps native browser controls responsive while document scripts,
layout and painting run on a document worker. Inspectors can receive input during
page work, and Stop and navigation retain cancellation and document recovery.
This uses worker threads in one process; it does not add a renderer sandbox or
establish complete compatibility with a particular website.

Current source builds also include a smoother system-font default and a clearer
cat-head bookmark icon. **Settings → Appearance → Browser font** offers System,
Sans serif, Serif, Monospace and Original pixel, with a preview before Apply.
The choices use installed font data; no font files are bundled or downloaded,
and webpages retain their own typography. These appearance changes are included
in the published download.

The published download decodes WOFF2, OpenType and variable web fonts, shapes
text by the tables of its font and orders right-to-left text. It draws far more
of SVG, lays out MathML formulas, opens XHTML, SVG and XML files as pages, and
adds Web Crypto, more Content Security Policy and cookie checks, and permission
prompts for local network access. Website support remains partial.

| Area | Integrated capabilities and boundaries |
| :--- | :--- |
| **JavaScript** | Supported async/await, generators, async iteration, BigInt and UTF-16/RegExp operations, with remaining syntax, built-in and host-API gaps. |
| **Documents and DOM** | Native identity, templates, clone/import, mutations, observers, Range and event interfaces. XHTML and XML documents open as pages, and `DOMParser` parses XML. Native Custom Elements and Shadow DOM remain incomplete. |
| **Requests and resources** | Main-document asynchronous XHR, selected Window Fetch requests, native request/response bodies, and supported readable/writable streams with piping. Broader request modes and contexts, streaming uploads, and complete stream behavior remain unfinished. |
| **Styles and presentation** | Supported sizing math, viewport units, flex and authored grid columns, relational selectors, interaction states and SVG styling share the renderer and input paths. Full CSS and graphics coverage remain incomplete. |

The [compatibility report](docs/COMPATIBILITY.md) records measured framework and
website results with their tested builds. Component tests and source changes do
not establish a new application result.

### Active document foundation

The [foundation sequence](docs/ROADMAP.md#active-foundation-sequence) covers
parsing, DOM, XML/XHTML, elements, forms, editing, lifecycle and native components.
The [P1–P6 milestones](docs/ROADMAP.md#current-product-sequence) connect that work to
usable documents, layout, requests, navigation, resources and original media.

The wider [language, rendering and platform priorities](docs/ROADMAP.md#language-rendering-and-platform-priorities)
cover JavaScript/Intl and WebAssembly, CSS and graphics, audio/video and real-time
communication, storage and background execution, device access, accessibility and
native browser integration. This includes WebGL/WebGPU, streaming media,
camera/microphone/screen capture and WebRTC. These capability families are required
development targets; [Capabilities](docs/CAPABILITIES.md) records current support.

The broader CSS program follows the document foundation; required shared
interfaces can advance earlier. Process isolation and GPU acceleration remain
planned.

Milestones require their browser behavior to work together. The
[standards and fixture inventory](docs/HTML_FOUNDATION_COVERAGE.json) records
reference inputs, not complete standards support or website compatibility.

---

## Inside the engine

```mermaid
flowchart TD
    LOAD["Network and local resource loading"]

    LOAD --> HTML["HTML parsing"]
    LOAD --> CSS["CSS parsing and rules"]
    LOAD --> JS["JavaScript and DOM APIs"]
    LOAD --> ASSETS["Image, font, and supported media processing"]

    HTML --> DOM["DOM and document state"]
    JS <--> DOM
    DOM -->|"Resource references"| LOAD
    JS -->|"Resource requests"| LOAD

    DOM --> LAYOUT["Style resolution and layout"]
    CSS --> LAYOUT
    ASSETS -->|"Metrics and dimensions"| LAYOUT

    LAYOUT --> PAINT["Software rendering"]
    ASSETS -->|"Images, glyphs, and video frames"| PAINT
    JS -->|"Canvas bitmaps"| PAINT
    ASSETS -->|"Audio samples"| AUDIO["Native audio output"]

    PAINT --> SHELL["Native Windows shell"]
    SHELL -->|"Input"| DOM
    SHELL -->|"Events and timers"| JS
```

*A component overview of the current engine.* Initial loading and parsing prepare
the document for its tab’s worker, which manages document state, script execution,
layout, and page painting. The native shell handles browser controls, input
routing, and frame presentation. Audio uses a separate output path. The application
currently runs in **one Windows process with worker threads**.

The loading box represents the browser’s resource coordination, policy checks,
and loading mechanisms. The arrows show relationships between components rather
than direct function calls or exact scheduling. See
[architecture and boundaries](docs/ARCHITECTURE.md).

## Scope

The sections below describe current implementation coverage. The
[roadmap](docs/ROADMAP.md#language-rendering-and-platform-priorities) defines the
broader required target.

<details>
<summary><strong>🖼️ Image formats and fonts</strong></summary>

Supported decoder families include PNG/APNG, GIF, JPEG, WebP, TIFF, BMP,
ICO/CUR, TGA, PCX, QOI and Netpbm, with format-specific boundaries and checked
resource limits. The [image workshop](pages/image-workshop.html) demonstrates
selected static and animated cases. Higher-depth samples convert to the browser's
eight-bit RGBA output; this is not complete color-profile or HDR support.

TrueType and CFF outlines, WOFF1 and WOFF2 fonts, font collections and variable
fonts have original parsing and rasterization, and text is shaped by the layout
tables of its font. Hinting, color emoji and WOFF2 data that refers to the static
Brotli dictionary remain gaps. AVIF, HEIF/HEIC and JPEG XL are not implemented. See the [format matrix](docs/CAPABILITIES.md#image-and-font-formats)
for the supported variants and current limits.

</details>

<details>
<summary><strong>🖥️ Browser, navigation, and resources</strong></summary>

Native tabs/windows and guarded current, new-tab, and new-window link actions are
implemented. Right-click a link for **Open in new tab**, **Open in new window**, or
**Copy link address**. **Settings → Open new tabs in** selects Background (the
default) or Foreground; choose **Apply** to save it. Ctrl-click and middle-click
follow that preference, with Shift reversing it. The new-tab button and Ctrl+T
select the new blank tab.

Right-click page background for **Back**, **Forward**, **Reload**, and **View
source**. History commands are disabled when unavailable; **Stop** appears while
loading. Link cursor and status hints follow the displayed page frame.

Address search supports Google by default, Bing,
DuckDuckGo, or None; explicit URL/file intent remains distinct. Settings,
bookmarks, optional history, downloads, and diagnostics are available within their
contracts. Named contexts, script-opened windows, and wider accessibility remain gaps.

Trust data contains a pinned, conservative **98-authority Mozilla NSS subset**
with provenance and explicit custom-store replacement. It is public data, not an
external TLS engine or a guarantee that every HTTPS site will connect. See
[HTTPS trust](trust/README.md) and [security](SECURITY.md).

</details>

<details>
<summary><strong>🧩 JavaScript, DOM, events, and rendering</strong></summary>

Finite shared primitives include live Document/Node child lists, genuine roots,
ordinary tree cloning and outerHTML. Supported hidden/text-input operations,
created checkboxes/radios and checkbox/TEXTAREA fragments preserve native form
state. TEXTAREA and radio clones retain independent live/default state. Unsupported
control, resource and ownership cases still reject without partial publication.

Finite base/derived classes, supported async/await and generator forms, BigInt,
weak collections and ordinary-object Proxy/Reflect operations are implemented.
Their syntax, traps and host coverage remain bounded. Inert templates, supported
clone/import/mutations, observers, Range and author properties use real native
identities. Full native Custom Elements/Shadow DOM, arbitrary input-type
transitions, modules and broader host APIs remain gaps. Supported mouse, keyboard,
focus, wheel, animation and error events preserve branded state. Listener objects
resolve `handleEvent` at delivery; wider event/pointer behavior remains limited.

The software renderer supports calculated spacing, custom properties, rounded boxes
and implicit single-column grids. Support for Google Search, Images, and Maps
remains partial. See the
[capability matrix](docs/CAPABILITIES.md) and [compatibility results](docs/COMPATIBILITY.md).

</details>

<details>
<summary><strong>🎞️ Media and current playback limits</strong></summary>

Selected local IVF/VP8, PCM audio, and constrained Matroska A/V use original
decoders. Finite version-zero single-vector interframes, source replacement,
seeking, native controls, and selected script playback operations are supported
under their contracts. Supported network media uses bounded complete responses
with explicit source and credential policies.

Wider interframe modes, hidden frames, streaming, multiple players, dynamic
crossOrigin controls, and full HTMLMediaElement behavior remain outside the
implemented scope. **Ordinary YouTube playback is unsupported.** Controlled
output checks do not establish physical audibility or general device compatibility.

</details>

---

## Build

### 1 · Prepare Windows x64

Use Microsoft C++ build tools/Windows SDK, **Rust 1.99.1 MSVC**, and **Python 3.14.8**
for verification scripts. From your source checkout:

```powershell
rustup toolchain install 1.99.1 --profile minimal --component clippy --no-self-update
python tools/accept_license.py --show
```

### 2 · Read the terms, then build

The following records an affirmative **personal-scope** acceptance. Run it only
after reading and deciding to accept the exact terms:

```powershell
python tools/accept_license.py --accept-license 34003a38eeb1db77472c307e23b5a5540c7625c50d9f0ea0dc7bacf6e5b9b749 --license-scope personal
.\Build.cmd
```

Use `--license-scope organization` only with the required organizational authority.
Missing or changed-text acceptance blocks builds and ordinary execution; help and
license viewing remain available.

For repeated local development, use **`.\build_dev.cmd`** to reuse the incremental
development cache. Use **`.\Build.cmd`** for normal optimization; the release
workflow builds and packages prereleases without test gates by default. Both write `ChezCat.exe`; run
them sequentially. See the
[development build settings](docs/BUILDING.md#faster-local-iteration).

### 3 · Run with the matching resources

`Build.cmd` writes **`ChezCat.exe`** beside the project. Keep its accompanying
pages, assets, trust data, and notices together. Rust and Python are development
tools, not application runtime dependencies.

When reporting a result, copy the full About/build information. The `dev` ordinal
is derived from public Git history, so it can differ from the latest PR number;
record the full source revision and clean/dirty state. Preserve any local changes
and the executable identity when a dirty build needs exact reproduction.

<details>
<summary><strong>🧪 Verification and development checks</strong></summary>

For ordinary PRs, compile where relevant and run the small reproduction or tests
that exercise the change. Include a targeted negative check for a changed security
or resource boundary. During the unstable prerelease stage, releases compile and package with tests
skipped by default; no separate local Windows run is required. See
[build-only prerelease delivery](docs/RELEASING.md#build-only-prerelease-delivery).
The [build guide](docs/BUILDING.md#choose-the-right-verification-scope) also
documents the complete offline verifier for optional local use.

Routine hosted checks inspect snapshot privacy, package configuration and public
summary handling. Physical desktop, audio-device, and public-site
observations are separate evidence. See [building and testing](docs/BUILDING.md)
and the [release procedure](docs/RELEASING.md).

</details>

## Documentation

| Explore | What you will find |
| :--- | :--- |
| 🗺️ [**Roadmap**](docs/ROADMAP.md) | Development direction, major milestones, dependencies, and future architecture. |
| 🧱 [**Standards and fixture inventory**](docs/HTML_FOUNDATION_COVERAGE.json) | Pinned document-foundation standards and reference inputs. |
| 📋 [**Capabilities**](docs/CAPABILITIES.md) | Implemented behavior, explicit limits, and unsupported areas. |
| 🧪 [**Compatibility**](docs/COMPATIBILITY.md) | Versioned framework/workflow observations and first remaining blockers. |
| 🏗️ [**Architecture**](docs/ARCHITECTURE.md) | Component ownership, execution, rendering, and security boundaries. |
| 📐 [**Feature contracts**](docs/FEATURE_CONTRACTS.md) | Browser behavior and compatibility expectations. |
| 🔧 [**Build guide**](docs/BUILDING.md) | Toolchain, source builds, and verification. |
| 📦 [**Release procedure**](docs/RELEASING.md) | Verified builds, release history, and delivery requirements. |
| 📝 [**Changelog**](CHANGELOG.md) | Recorded source history. |

## Development and reporting

Development uses reviewed pull requests with checks appropriate to the changed
behavior.

For bug reports and contributions, read [CONTRIBUTING.md](CONTRIBUTING.md). For
security concerns, follow [SECURITY.md](SECURITY.md).

<details>
<summary><strong>🔎 Connection-only diagnostics</strong></summary>

Use `--diagnose URL --report FILE`; optional `--diagnose-allow-host HOST` entries
restrict destinations before DNS. These reports run no page scripts or
subresources and do not establish page usability. See the
[T1 contract](docs/FEATURE_CONTRACTS.md).

</details>

---

## Licensing

ChezCat™ is a trademark of the individual named as licensor in the [LICENSE](LICENSE).
For licensing, permission to use the name or logo, or contractual notices, contact
[legal@bitmadd.com](mailto:legal@bitmadd.com). See the
[branding guidelines](docs/BRANDING.md) for attribution and modified builds.

ChezCat is **source-available under [CSAPUL 1.1](LICENSE)** for the releases
designated in [LICENSE_SCOPE.md](LICENSE_SCOPE.md). Personal and ordinary internal
workplace use, source review, and permitted private modifications are allowed
under its terms. General redistribution, hosted access, and independent commercial
offerings remain restricted; the exact license controls.

**This is not an OSI-approved open-source license.** Independent third-party terms
and valid grants for earlier releases remain unchanged.

<details>
<summary><strong>License identity and related policies</strong></summary>

License SHA-256: `34003a38eeb1db77472c307e23b5a5540c7625c50d9f0ea0dc7bacf6e5b9b749`.

[License acceptance](docs/LICENSE_ACCEPTANCE.md) · [Third-party notices](THIRD_PARTY_NOTICES.md) · [Branding](docs/BRANDING.md) · [Changes from 1.0](licensing/CHANGES-1.1.md)

</details>

<div align="center">

**An original engine. Measured progress.**

[Roadmap](docs/ROADMAP.md) · [Build guide](docs/BUILDING.md) · [Compatibility](docs/COMPATIBILITY.md)

</div>
