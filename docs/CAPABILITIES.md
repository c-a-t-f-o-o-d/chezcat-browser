# Browser capabilities and limits

[Home](../README.md) · [Roadmap](ROADMAP.md) · [Compatibility](COMPATIBILITY.md) · [Documentation](README.md)

ChezCat implements a growing part of the web platform. This page says, area by
area, what the browser does today and what it does not do yet. No area is
complete.

The browser engine, networking, rendering and decoders are original Rust with no
third-party production Cargo dependencies. Windows APIs provide the window,
input, files and sound output; they do not replace the engine or the decoders.

The current published prerelease is
[0.87.0-alpha.1](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.87.0-alpha.1),
from tagged source `3070b26db92347c771967a28dee7e152aa139ce9`. This page describes
the source on `main`. Changes merged after that tag are not in the published
download; the [changelog](../CHANGELOG.md) says what each version contains and the
[release record](RELEASING.md#current-verified-release) identifies the download.

This page describes what the source contains. It is not a list of websites that
work: [Compatibility](COMPATIBILITY.md) keeps the results measured on real
applications, each tied to the source that was measured.

## The largest gaps

Read these first if you are deciding whether to try the browser.

- **Sign-ins do not last.** Cookies are kept in memory only and are gone when the
  browser closes. Pages have no storage of their own (`localStorage`,
  `sessionStorage`, IndexedDB).
- **Frames are empty.** The content of an `iframe` is not loaded or shown.
- **Most web video and audio does not play.** MP4, H.264, AAC, MP3, VP9, AV1 and
  Opus playback are not available.
- **Several common CSS features are missing:** floats, sticky positioning,
  animations and transitions, shadows, gradients, `@import`, and table cells that
  span columns or rows.
- **Several common script features are missing:** workers, WebSocket,
  WebAssembly, custom elements, shadow DOM, `Intl`, class fields, `import` and
  `export` between modules, and page dialogs such as `alert`.
- **One process.** A page runs on worker threads inside the browser process. There
  is no operating-system sandbox around a page yet.
- **HTTP/1.1 only.** HTTP/2 and HTTP/3 are not implemented, and responses are not
  cached between visits.
- **Windows x64 only,** as a portable ZIP. There is no installer, no automatic
  update, no printing, no extensions and no screen-reader support.

## Browser and platform

| Area | Works | Not yet |
| :--- | :--- | :--- |
| Windows and tabs | Several windows and tabs, a new-tab button, opening links in a new tab or window, full screen, and Back, Forward, Reload and Stop. The controls stay usable while a page loads or runs scripts. | Tabs are not restored when the browser starts again. |
| Addresses and search | HTTP, HTTPS and local files. The address bar searches with Google, Bing, DuckDuckGo or no provider. A built-in home page. | — |
| Bookmarks, history and downloads | A bookmark bar and folders, optional history, and downloads that are marked as coming from the internet. | No import from other browsers and no sync. |
| Tools | Find in page, zoom from 50% to 300%, view source, and an inspector with the document tree, a console and network activity. | Printing and saving a page. |
| Passwords | A local password manager that offers to save and fill. Each vault is encrypted and its key is protected by the Windows account. See [Passwords](PASSWORDS.md). | Filling covers simple same-origin HTTPS forms only. No sync, import, export or password generator. The cryptography is original and has not been audited. |
| Appearance | 100 built-in [themes](THEMES.md) with a catalog, favorites and preview, a choice of font for the browser's own controls, and an optional setting that darkens pages. | Custom and imported themes. |
| Privacy controls | A panel that clears history, cookies and learned HTTPS rules, and an option to clear when the window closes. No telemetry and no advertising. | A separate private window. |
| Delivery | A portable ZIP with a checksum list and a record of the source it was built from. | Installer, update check and signed upgrades. |
| Isolation | Each page runs on its own worker threads with cancellation, deadlines and watchdogs, so a busy page does not freeze the browser's controls. | Separate processes and an operating-system sandbox. Because everything is in one process, a crash can take every tab with it. |
| Accessibility | Tab reaches links and fields in a page, and the keyboard focus is outlined. | A screen-reader interface. |

## Pages and scripts

The script rows were checked by running each feature in the engine.

| Area | Works | Not yet |
| :--- | :--- | :--- |
| HTML and XML | HTML is read with the standard tokenizer and tree-building rules, including SVG and MathML content and `document.write` while the page is being read. XHTML, SVG and XML files open as pages. | Showing a page while it is still arriving, `document.write` after the page has loaded, and `<?xml-stylesheet?>`. |
| Frames | — | The content of an `iframe` is not loaded or shown. |
| The document tree | Creating, finding, changing, moving and removing content, with `innerHTML`, `outerHTML`, templates, ranges, tree walkers, `DOMParser`, `XMLSerializer` and `MutationObserver`. | Custom elements, shadow DOM, `insertAdjacentHTML`, text selection by scripts (`getSelection`) and editable content. |
| JavaScript language | `let` and `const`, arrow functions, classes with inheritance, destructuring, spread, template literals, optional chaining, generators, `async` and `await`, `for await` over asynchronous sources, `eval`, and regular expressions with named groups, look-behind and Unicode properties. | Class fields (public and `#private`) and static blocks, generator methods in object literals, asynchronous generators, `with`, and `import` and `export` between modules. |
| Built-in objects | `Promise`, `Map`, `Set`, `WeakMap`, `Symbol`, `Proxy`, `Reflect`, `JSON`, `Math`, `Date`, typed arrays and `structuredClone`. | `Intl` and most locale-aware methods, `BigInt` arithmetic, `WeakRef`, `SharedArrayBuffer`, iterator helpers, `matchAll` and `normalize` on strings, and WebAssembly. |
| Events and input | Mouse buttons (`mousedown`, `mouseup`, `click`, `dblclick`, `auxclick`), keys (`keydown`, `keyup`), focus, `input`, `change` and `submit`, with custom events and `EventTarget`. Tab moves the focus between links and fields. | Mouse movement, pointer, touch, wheel, scroll and resize events, drag and drop, and `click()` or mouse events sent by a script. |
| Forms | Text, search, telephone, email, URL and password fields, check boxes, radio buttons, lists, text areas and buttons. Validation, reset, and sending with GET or POST. | Date, time, number, range, color and file fields, and `form.elements`. |
| Page services | Timers, `requestAnimationFrame`, `history.pushState` with Back and Forward, `matchMedia`, `getComputedStyle`, element sizes and positions, scrolling methods, `MessageChannel`, `BroadcastChannel`, Web Crypto on secure pages, `Blob`, `File`, `FormData`, `URL`, `TextEncoder` and `TextDecoder`. | `localStorage`, `sessionStorage`, IndexedDB, workers, service workers, `IntersectionObserver`, `ResizeObserver`, page dialogs (`alert`, `confirm`, `prompt`), the methods of the `dialog` element, windows opened by scripts, `navigator.clipboard`, full screen for a part of a page, notifications, location, camera and microphone. |

## Rendering and resources

| Area | Works | Not yet |
| :--- | :--- | :--- |
| CSS selectors and cascade | Style sheets and inline styles, attribute and structural selectors, `:is()`, `:where()`, `:not()`, `:has()`, custom properties with `var()`, `calc()`, cascade layers, and media queries for window size, hover and color preference. Every CSS color syntax. | `@import`, `@supports`, container queries, and content made with `::before` and `::after`. |
| Layout | Block and inline layout, flexible boxes, tables, grids with authored columns, and relative, absolute and fixed positioning with stacking order. Panels with `overflow` scroll with the wheel. | Floats, sticky positioning, multiple columns, grid rows and named areas, table cells that span columns or rows, collapsed table borders and vertical writing. |
| Text | Fonts chosen by family, weight, width and slant. Text is shaped with ligatures, kerning and marks. Arabic, Hebrew and other right-to-left text, and nine Indic scripts when the page brings a font for the script. Letter and word spacing, indentation and list markers. | Justified text, hyphenation and color emoji. |
| Painting | Background colors and one background image per box with size, position, repeat and clipping. Borders, rounded corners, opacity and the `translate` property. All painting is done in software. | Shadows, gradients, filters, blend modes, rotation and scaling, CSS animations and transitions, and GPU acceleration. |
| Canvas | A 2D canvas with `fillRect`, `clearRect` and reading pixels back with `getImageData`. | Paths, text, pictures, transforms, gradients, `putImageData`, export with `toDataURL`, and WebGL. |
| SVG | Inline SVG and SVG image files: shapes, paths, text (also on a path), gradients, patterns, markers, clipping, masks, filter effects, `use`, animation elements and HTML inside `foreignObject`. Shapes and links in inline SVG respond to the pointer, and scripts can measure them. | 3D transforms and CSS animation in SVG images. Scripts and outside resources in an SVG image file stay inactive by design. |
| MathML | Formulas with fractions, roots, scripts, limits, stretched operators and tables, using the installed math font. | Table lines and the old `mathvariant` values. |

### Image and font formats

A format name means the common forms of that format, not every option of it.
The [image workshop](../pages/image-workshop.html) contains original examples.

| Format | Works | Not yet |
| :--- | :--- | :--- |
| PNG, APNG, GIF, WebP | Still and animated pictures, with transparency. | — |
| JPEG | Baseline and progressive pictures, with Exif orientation. | Arithmetic, lossless and hierarchical JPEG. |
| TIFF, BMP, ICO, CUR, TGA, PCX, QOI, Netpbm | The common forms of each. | BigTIFF, further pages of a TIFF and unusual sample layouts. |
| SVG | As in the SVG row above, in files of up to 8 MiB. | — |
| AVIF, HEIF/HEIC, JPEG XL | — | Not implemented. |
| Fonts | TrueType, OpenType with CFF and CFF2 outlines, WOFF1, WOFF2, font collections and variable fonts. Scripts can load fonts with `FontFace` and `document.fonts`. | WOFF2 data that uses the static Brotli dictionary, hinting and color fonts. |

Color profiles are not applied, and pictures are held with eight bits per channel.

## Networking and security

| Area | Works | Not yet |
| :--- | :--- | :--- |
| HTTP | HTTP/1.1 with redirects, gzip and deflate decoding, form posts and up to three connections for one page. | HTTP/2, HTTP/3, Brotli and Zstandard responses, proxies, HTTP sign-in prompts and a response cache. |
| HTTPS | Original TLS 1.3 and TLS 1.2. Certificates are checked against a reviewed set of 98 authorities from Mozilla, or against a file that you name with `--trust-file`. Sites that require HTTPS (HSTS) are remembered. | Session resumption, client certificates, revocation checks, Certificate Transparency and the Windows certificate store. Missing intermediate certificates are not fetched. |
| Cookies | Session cookies with `Secure`, `HttpOnly`, `SameSite`, prefixes and public-suffix rules. | Cookies that survive a restart. |
| Page security rules | Content Security Policy for scripts, styles, fonts, images and media. Mixed-content blocking, CORS, `nosniff`, Fetch Metadata headers and blocked ports. | The other Content Security Policy directives, and sandboxed frames. |
| Local network | A public page needs your permission before it contacts a device on your network or a service on this computer. The permission lasts for the tab. | — |
| Requests from scripts | `fetch` and `XMLHttpRequest` with CORS, request and response objects, aborting, and readable, writable and transform streams. | WebSocket, server-sent events (`EventSource`) and synchronous `XMLHttpRequest`. |

## Media

| Area | Works | Not yet |
| :--- | :--- | :--- |
| Video and audio | One player with native controls for VP8 video in IVF files, PCM sound and a constrained form of Matroska. Scripts can play, pause and seek. | MP4, H.264, AAC, MP3, WebM, VP9, AV1, Vorbis and Opus playback, streaming, and more than one player on a page. `canPlayType` does not claim any common web format. |
| In progress | An original Opus decoder and the first parts of a VP9 decoder are in the source. | They are not connected to playback. |

<a id="remaining-capacity-correction"></a>

## Size and work limits

The browser refuses input that is larger than it can handle safely, and says so.
A refusal for size is different from a missing feature. The main limits are:

| What | Limit |
| :--- | :--- |
| HTML text of a page from the network | 2 MiB |
| HTML text of a local file | 32 MiB |
| Elements and other nodes in one page | 262,144 |
| One picture | 32 MiB of data, 4,194,304 pixels, 16,384 pixels on a side |
| One animated picture | 256 frames |
| One canvas | 16,384 pixels on a side |
| Redirects for one request | 5 |

Scripts, style sheets, layout and decoding also have limits on work and time, so
that a page cannot hold the browser forever.

## How this page is kept

This page was last reviewed in full on December 25, 2026 against source
`8b77987465fd9294670fed50647e521f648e6bdf`. Statements about scripts come from
running each feature in the engine. Statements about the other areas come from
reading the source. No website was visited for this page.

A statement here says that a feature is in the source. It does not say that a
given website works. [Compatibility](COMPATIBILITY.md) records what was measured,
[Feature contracts](FEATURE_CONTRACTS.md) records the lasting behavior and
security commitments, and the [roadmap](ROADMAP.md) says what comes next.
