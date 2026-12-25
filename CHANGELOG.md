<div align="center">

# Changes

*Source history, measured progress, and immutable published snapshots.*

[Home](README.md) · [Roadmap](docs/ROADMAP.md) · [Compatibility](docs/COMPATIBILITY.md) · [Release procedure](docs/RELEASING.md)

</div>

---

> [!NOTE]
> Versioned entries below retain their historical scope and measured source. Their
> original gaps and release-time procedures do not override the current roadmap
> or imply that later source changes are present in an old download.

## 0.87.0-alpha.1

Published [v0.87.0-alpha.1](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.87.0-alpha.1)
on December 25, 2026 at 2:18:45 PM CST from
`3070b26db92347c771967a28dee7e152aa139ce9`. The [build-only workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/51841027998)
compiled and packaged the release, then compared all four downloaded files
with the originals. See the [asset table](docs/RELEASING.md#0870-alpha1-assets)
and [checksums](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.87.0-alpha.1/SHA256SUMS).

### What's new since 0.86.0-alpha.1

This is a large source update. The list below is drawn from the changes merged
since 0.86.0-alpha.1. It describes what the source contains; it is not a set of
results measured on websites for this release.

#### Appearance

- In the six themes with string lights, including the default Midnight String Lights, the strand now hangs behind the tabs. Bulbs show before the first tab, between tabs and across the free part of the strip, and no bulb covers a tab label or a control.
- The tab strip and the toolbar are lower, which gives a page 28 more pixels of height.
- The theme catalog has a dimmer for the lights. It appears only for a theme that has lights, while theme artwork is on.

#### Text and fonts

- Web fonts in WOFF2 files, font collections, OpenType fonts with CFF outlines and variable fonts are decoded. Font faces are matched by width, slant and weight, and fonts of other origins load with CORS.
- Text is shaped by the layout tables of its font. Right-to-left text is ordered and joined, and text in nine Indic scripts is written with conjuncts and reordered signs when the page brings a font for the script.
- A page from the network is shown without waiting for its fonts, and scripts can load fonts and wait for them.
- Letter spacing, word spacing and text indentation are applied, and words, quoted text and symbols stay together in more wrapping cases.

#### Graphics, formulas and document types

- SVG gains text (including text on paths, right-to-left and vertical text), patterns, markers, gradients, clipping, masks, filter effects, animation, pictures and HTML inside `foreignObject`, and `use` of elements from same-site files. Shapes, text and links inside inline SVG respond to the pointer.
- MathML formulas are laid out.
- XHTML, SVG and XML files open as pages. Scripts can parse XML with `DOMParser` and write documents and elements as XML text.
- Every CSS color syntax is read in pages, drawings and canvases.

#### Pages, layout and scrolling

- HTML is tokenized and built into a tree with the specified states and insertion modes, including SVG and MathML content and markup that a script writes while the document is being parsed.
- Tables place captions, headers and footers and size automatic columns by priority. Lists draw disc, circle, square, alphabetic, Roman and leading-zero markers.
- Background images honor explicit sizes, repeat on both axes, positioning and clipping boxes and rounded corners. Images honor rounded corners, more size constraints and `object-fit: scale-down`.
- The `translate` property, calculated line heights, opacity and font sizes, and physical length units are supported.
- Windows and elements support `scrollTo`, `scrollBy` and `scrollIntoView` with options. The wheel and Shift+wheel scroll nested panels, keyboard focus is revealed inside a panel, and scrolled sections stay visible below fixed headers.
- Select controls follow options and groups that scripts add, move and remove. Text fields expose selection ranges, and checkboxes keep their indeterminate state.
- Tab and a press focus links and elements with a tab index, Enter opens a focused link, and mouse button events reach plain page content.

#### Scripts

- Web Crypto on secure pages: SHA-2 digests, HMAC, AES-GCM, PBKDF2 and HKDF, key generation, raw and JWK import and export, key wrapping, `crypto.getRandomValues` and `crypto.randomUUID`.
- Matrix and quadrilateral geometry objects, SVG geometry methods, and measurement of lines and ranges.
- The script engine frees dropped objects between the tasks of a page and in more places during long scripts, does less repeated work in property reads, calls and DOM walks, and uses less native stack for nested code.
- The status line says when scripts could not start on a page.

#### Security and privacy

- Content Security Policy covers inline style attributes, sandbox permissions for forms and downloads, host and path matching across redirects, and `upgrade-insecure-requests` for subresources, forms, Fetch and XHR.
- Fetch Metadata headers are sent on navigations and on script, image and stylesheet requests. More cases of `Cross-Origin-Resource-Policy`, `Cross-Origin-Embedder-Policy`, `nosniff` and response MIME types are honored.
- A public page needs permission before it contacts a service on the local network or on this computer, including through IPv6 transition addresses. HTTP requests to reserved service ports are blocked.
- HTTPS rules that sites declare (HSTS) are learned, kept in the profile and can be cleared. Certificate checks enforce name constraints for DNS names, IP addresses, email addresses and URIs, and accept certificates with RSA-PSS-only keys.
- Cookies: prefix rules, SameSite handling for sandboxed content, separate host-only and Domain cookies, clearing on a site's request, and refreshed public suffix data.
- A privacy panel clears browsing state, and session cookies can be cleared on their own.
- Downloads are marked as coming from the Internet zone, get safer file names, and are staged and published through opened file handles, so a folder or link replaced during a save is refused.
- Saved passwords require account verification before deletion, clipboard copies expire, and password buffers are wiped.
- Saved activity reports redact addresses, URL paths and queries, and local paths.

#### Responsiveness and recovery

- A page is opened and decoded away from its network thread, browser controls stay responsive during loads and rendering, and busy page work is interrupted by a navigation.
- Painting skips more work that is off screen, and style, selector and hit-testing work is reduced on large pages.
- Save locks and staged files left by an abnormal exit are recovered at the next start.
- A page that was cut by a layout limit reports which limit cut it.

#### Media, early work

- A `MediaSource` interface accepts IVF video, and WebM segments are parsed.
- An original Opus audio decoder and the first parts of an original VP9 decoder are in the source. They are not connected to page playback, and `canPlayType` does not claim them. Most web video remains unsupported.

### Running this experimental build

Extract the entire Windows x64 ZIP and start `ChezCat.exe` or `Run.cmd`.
The release build skips test suites, trust-data regeneration, and runtime
qualification. Website compatibility remains partial.

## 0.86.0-alpha.1

Published [v0.86.0-alpha.1](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.86.0-alpha.1)
on December 15, 2026 at 9:29:55 AM CST from
`3844940eb17d3b8c1d812317144da0b15af27f82`. The [build-only workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/49574734101)
compiled and packaged the release, then compared all four downloaded files
with the originals. See the [asset table](docs/RELEASING.md#0860-alpha1-assets)
and [checksums](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.86.0-alpha.1/SHA256SUMS).

### What's new since 0.85.0-alpha.2

- Browse 100 built-in themes in Settings. Search by name, filter by family or light and dark appearance, save favorites, and preview a theme before applying it.
- The default Midnight String Lights theme uses a smaller cat illustration on a plain homepage background. The browser repaints less of the background during typing and hover changes.
- Pages can switch supported text, checkbox, and radio input types while preserving more of the form's state. Hidden inputs can become text fields, checkboxes, or radio buttons. The last two transitions are included in [#1533](https://github.com/c-a-t-f-o-o-d/chezcat-browser/pull/1533).
- Flex and grid layouts handle more alignment options, wrapping directions, and shorthand properties. Scripts can read more inline and computed styles. Invalid assignments preserve existing declarations in more cases.
- Scripts can read live named attributes through `NamedNodeMap`, and detached select controls track their first option.

### Running this experimental build

Extract the entire Windows x64 ZIP and start `ChezCat.exe` or `Run.cmd`.
The release build skips test suites, trust-data regeneration, and runtime
qualification. Website compatibility remains partial.

## 0.85.0-alpha.2

Published [v0.85.0-alpha.2](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.85.0-alpha.2)
from source `5ec40292d4b34d80e7d508ea8cd3bcf64cc6bc07` on December 13, 2026 at 12:17:35 PM CST.
The [build-only workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/49144851596)
compiled, packaged and published the four assets. Tests and runtime qualification
were skipped. The publication job compared its downloads with the packaged bytes.
See the [asset table](docs/RELEASING.md#0850-alpha2-assets) and
[checksums](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.85.0-alpha.2/SHA256SUMS).

Cumulative browser changes since `v0.84.0-alpha.2`, with expanded native
requests and streams, document lifecycle and messaging support, improved
JavaScript behavior and text layout, and refreshed browser controls.

**Build-only prerelease:** automated test suites, trust-data regeneration and
runtime qualification are skipped. The workflow builds and packages the selected
source and publishes its exact hashes; this is not a validated browser release.

This candidate also includes nested-flex baseline placement and computed text
style inheritance for anonymous flex items. It replaces the alpha.1 attempt,
which stopped in the trust-data tool before compilation and published no assets.

### Browser controls and navigation

- Refresh the bundled homepage with the local cat mark, search through the
  configured address-bar provider, a Roadmap link, a clearer Testing page
  link, and the running build identity.
- Use the existing cat bookmark artwork consistently in the bookmark bar,
  overflow popup and bookmark drag preview.
- Keep Stop/Refresh tied to navigation and document loading. Ordinary page
  input, background timer work and layout updates no longer independently
  switch the button to Stop. Preserve cancellation when input resumes after
  stopping a load.
- Keep link cursors and status hints aligned with the worker frame actually
  on screen. Add page background menus for navigation, reload, source and
  Stop, and a saved background/foreground preference for new link tabs.
- Improve fragment navigation, including preserved fragment identity,
  matching targets, focus after scrolling, and revealing eligible hidden
  content and closed disclosures.

### Requests, bodies and streams

- Expand main-window Fetch with guarded same-origin and CORS requests,
  supported credentials, redirects, referrer policies, extension methods,
  integrity checks, and document-scoped preflight caching.
- Deliver supported identity-coded Fetch response bytes before completion.
  Add native Request/Response bodies, default and fixed-buffer BYOB readers,
  and guarded buffered uploads using strings, URLSearchParams, buffers/views,
  Blob/File and multipart FormData.
- Add immutable Blob and File values, Blob reads and byte streams, native
  FileReader operations, FormData and FormDataEvent, and supported native
  multipart and plain-text form POST navigation.
- Expand XMLHttpRequest with early filtered headers, bounded download
  progress and partial text, active timeout updates, native Blob responses,
  and additional buffered request-body forms.
- Add programmable readable value streams, writable sinks and writers,
  queuing strategies, async iteration, pipeTo/pipeThrough, value-stream tee,
  and TransformStream. Preserve backpressure, cancellation, errors and
  document-lifetime cleanup on supported paths.

### Document lifecycle, history and messaging

- Improve classic-script scheduling and result delivery, including deferred
  and asynchronous parser scripts, connected inline execution and supported
  preparation after DOM changes.
- Coordinate DOMContentLoaded, load completion, pageshow, pagehide,
  visibility changes, unload and beforeunload with the owning document.
  Preserve eligible work during provisional or refused navigation and
  discard work belonging to retired documents.
- Add trusted disclosure toggle notifications and named details-group
  exclusivity, including supported detached-tree behavior.
- Expand session-history state from primitives to supported object graphs
  and native value types, preserving identity and checked reconstruction.
- Add supported Window structured cloning and messaging, MessageChannels
  and MessagePort transfer, fixed ArrayBuffer transfer, and same-origin
  BroadcastChannel delivery across admitted documents and tabs.
- Improve Window error and Promise-rejection reporting while retaining
  source provenance, realm ownership and cross-origin visibility rules.

### JavaScript

- Expand borrowed Array operations on supported native array-like receivers,
  including live reads, callbacks, mutation, sorting and copying.
- Improve ordinary Proxy descriptor/definition traps, custom well-known
  Symbol protocols, and ordered String and RegExp conversion behavior.
- Add exact BigInt literal parsing and numeric separators, improve radix
  Number rounding and significant-number formatting, and expand supported
  legacy script syntax with strict-mode checks.
- Improve RegExp construction, metadata, capture results, match indices,
  lastIndex and search/test behavior.
- Preserve exact UTF-16 strings and strengthen cancellation, storage,
  callback-order and recovery handling across supported language paths.

### Text layout and transport

- Expand horizontal white-space handling, standalone collapse/wrap
  components, inherited tab sizing and supported calculated tab lengths.
- Improve preserved-text wrapping, intrinsic widths and tab phases across
  inline fragments, including empty wrappers and signed inline margins.
- Improve line-height metrics, inline struts and supported image,
  inline-block and inline-flex baseline placement.
- Align supported horizontal row and row-reverse flex items on a shared
  first baseline, including baseline export from inline-flex containers.
- Construct TLS certificate paths from supported issuer candidates in any
  order after the leaf, trying alternate issuers while preserving trust,
  hostname, signature, validity, CA, usage and path-length checks. The bundled
  trust data is unchanged.
- Correct handling of zero and negative SVG image viewBox dimensions.

### Remaining limits

Web-platform coverage remains partial. These changes do not establish full
ECMAScript, HTML or CSS conformance, general live-service compatibility or
ordinary video-service playback. XML/XHTML byte parsing, native Custom
Elements and Shadow DOM, process isolation and other documented capabilities
remain incomplete.

Streams still lack programmable byte controllers, byte-stream tee, stream
transfer and complete Fetch integration. Streaming uploads, broader Fetch
contexts and several request options remain unfinished. ChezCat still uses
one Windows process with worker threads and original Rust implementation.
Historical application measurements retain their original source revisions.
See [Capabilities](docs/CAPABILITIES.md) and
[Compatibility](docs/COMPATIBILITY.md).


## 0.85.0-alpha.1

The immutable tag remains at `4d73775a01fb5e14b8b492ffd47b507f51705cfe`.
Its [workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/49143245304)
failed in the trust-data tool before compilation and produced no release assets.
The build-only alpha.2 release is the replacement attempt.

Cumulative browser changes since `v0.84.0-alpha.2`, with expanded native
requests and streams, document lifecycle and messaging support, improved
JavaScript behavior and text layout, and refreshed browser controls.

### Browser controls and navigation

- Refresh the bundled homepage with the local cat mark, search through the
  configured address-bar provider, a Roadmap link, a clearer Testing page
  link, and the running build identity.
- Use the existing cat bookmark artwork consistently in the bookmark bar,
  overflow popup and bookmark drag preview.
- Keep Stop/Refresh tied to navigation and document loading. Ordinary page
  input, background timer work and layout updates no longer independently
  switch the button to Stop. Preserve cancellation when input resumes after
  stopping a load.
- Keep link cursors and status hints aligned with the worker frame actually
  on screen. Add page background menus for navigation, reload, source and
  Stop, and a saved background/foreground preference for new link tabs.
- Improve fragment navigation, including preserved fragment identity,
  matching targets, focus after scrolling, and revealing eligible hidden
  content and closed disclosures.

### Requests, bodies and streams

- Expand main-window Fetch with guarded same-origin and CORS requests,
  supported credentials, redirects, referrer policies, extension methods,
  integrity checks, and document-scoped preflight caching.
- Deliver supported identity-coded Fetch response bytes before completion.
  Add native Request/Response bodies, default and fixed-buffer BYOB readers,
  and guarded buffered uploads using strings, URLSearchParams, buffers/views,
  Blob/File and multipart FormData.
- Add immutable Blob and File values, Blob reads and byte streams, native
  FileReader operations, FormData and FormDataEvent, and supported native
  multipart and plain-text form POST navigation.
- Expand XMLHttpRequest with early filtered headers, bounded download
  progress and partial text, active timeout updates, native Blob responses,
  and additional buffered request-body forms.
- Add programmable readable value streams, writable sinks and writers,
  queuing strategies, async iteration, pipeTo/pipeThrough, value-stream tee,
  and TransformStream. Preserve backpressure, cancellation, errors and
  document-lifetime cleanup on supported paths.

### Document lifecycle, history and messaging

- Improve classic-script scheduling and result delivery, including deferred
  and asynchronous parser scripts, connected inline execution and supported
  preparation after DOM changes.
- Coordinate DOMContentLoaded, load completion, pageshow, pagehide,
  visibility changes, unload and beforeunload with the owning document.
  Preserve eligible work during provisional or refused navigation and
  discard work belonging to retired documents.
- Add trusted disclosure toggle notifications and named details-group
  exclusivity, including supported detached-tree behavior.
- Expand session-history state from primitives to supported object graphs
  and native value types, preserving identity and checked reconstruction.
- Add supported Window structured cloning and messaging, MessageChannels
  and MessagePort transfer, fixed ArrayBuffer transfer, and same-origin
  BroadcastChannel delivery across admitted documents and tabs.
- Improve Window error and Promise-rejection reporting while retaining
  source provenance, realm ownership and cross-origin visibility rules.

### JavaScript

- Expand borrowed Array operations on supported native array-like receivers,
  including live reads, callbacks, mutation, sorting and copying.
- Improve ordinary Proxy descriptor/definition traps, custom well-known
  Symbol protocols, and ordered String and RegExp conversion behavior.
- Add exact BigInt literal parsing and numeric separators, improve radix
  Number rounding and significant-number formatting, and expand supported
  legacy script syntax with strict-mode checks.
- Improve RegExp construction, metadata, capture results, match indices,
  lastIndex and search/test behavior.
- Preserve exact UTF-16 strings and strengthen cancellation, storage,
  callback-order and recovery handling across supported language paths.

### Text layout and transport

- Expand horizontal white-space handling, standalone collapse/wrap
  components, inherited tab sizing and supported calculated tab lengths.
- Improve preserved-text wrapping, intrinsic widths and tab phases across
  inline fragments, including empty wrappers and signed inline margins.
- Improve line-height metrics, inline struts and supported image,
  inline-block and inline-flex baseline placement.
- Align supported horizontal row and row-reverse flex items on a shared
  first baseline, including baseline export from inline-flex containers.
- Construct TLS certificate paths from supported issuer candidates in any
  order after the leaf, trying alternate issuers while preserving trust,
  hostname, signature, validity, CA, usage and path-length checks. The bundled
  trust data is unchanged.
- Correct handling of zero and negative SVG image viewBox dimensions.

### Remaining limits

Web-platform coverage remains partial. These changes do not establish full
ECMAScript, HTML or CSS conformance, general live-service compatibility or
ordinary video-service playback. XML/XHTML byte parsing, native Custom
Elements and Shadow DOM, process isolation and other documented capabilities
remain incomplete.

Streams still lack programmable byte controllers, byte-stream tee, stream
transfer and complete Fetch integration. Streaming uploads, broader Fetch
contexts and several request options remain unfinished. ChezCat still uses
one Windows process with worker threads and original Rust implementation.
Historical application measurements retain their original source revisions.
See [Capabilities](docs/CAPABILITIES.md) and
[Compatibility](docs/COMPATIBILITY.md).

## 0.84.0-alpha.2

Published [v0.84.0-alpha.2](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.84.0-alpha.2)
from source `6d545ccff02eef521744c9d2a94640d4be6fb502` on 2026-12-06T15:37:10Z.
The [tagged Windows workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47666365708)
passed normal offline qualification, packaging and its extracted App/input journey.
All four public downloads passed independent checksum and static payload checks.
See the
[verified asset table](docs/RELEASING.md#verified-0840-alpha2-assets) and
[checksums](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.84.0-alpha.2/SHA256SUMS).

Cumulative browser changes since `v0.83.0-alpha.3`, including responsive native
controls during document processing, browser appearance improvements, and
expanded native DOM and JavaScript behavior.

### Browser responsiveness and appearance

- Native tabs run document scripts, layout and document painting on a document
  worker. Browser controls and inspectors can receive input while page work
  runs. Stop and navigation use independent cancellation, checked document
  identities and recovery of the committed page.
- Inspector, resource, media, history, clipboard and password-fill operations
  follow the document's current owner and reject retired work. Native
  authentication and vault access remain with browser-owned services.
- Browser controls use a smoother installed system font by default. Appearance
  settings offer System, Sans serif, Serif, Monospace and Original pixel, with
  staged preview, Apply/Cancel and persisted selection. Text fields, tabs,
  menus and dialogs use matching font measurements. Webpage fonts are unchanged;
  no font assets or runtime dependencies are added.
- The bookmark control now uses a prominent cat head with ears and whiskers.
  Unsaved pages show an outline; saved pages show a filled head with clear facial
  cutouts. Bookmark editing and keyboard shortcuts keep their existing behavior.

### DOM and object reflection

- Expanded native attribute operations, including `Element.toggleAttribute`,
  checked `NamedNodeMap` setters and removers, and attribute queries in supported
  initial child documents.
- Improved ordinary properties and inherited-method enumeration on
  `DOMImplementation` and `DOMParser`.
- Expanded live `HTMLCollection` and `NodeList` reflection, exact UTF-16 named
  property lookup, descriptor and Symbol handling, receiver preservation, and
  extensibility and integrity behavior.
- Extended supported Proxy and Reflect operations across descriptors, own keys,
  prototypes, extensibility, deletion and construction. Added revocable ordinary
  object proxies and improved supported Proxy behavior in object copying,
  spread/rest, JSON and `for-in`.

### Array behavior

- Expanded borrowed Array operations on functions, boxed primitive values and
  other supported non-Array receivers, including searches, callbacks,
  reductions, iterators, joining, mutation, sorting and copying.
- Improved ordinary Proxy receivers in supported Array operations, preserving
  live property checks, read/write/delete traps, sparse elements, callback order
  and observable partial mutations.
- Added or corrected `Symbol.isConcatSpreadable` and Array species handling for
  supported concatenation, slicing, mapping, filtering, flattening and splicing.
- Added borrowed `toReversed`, `toSorted`, `toSpliced` and `with` behavior for
  supported Function and primitive receivers. The checked `toReversed`,
  `toSorted`, `toSpliced` and `with` paths also support ordinary Proxy receivers.

### Language built-ins and exact strings

- Added `Object.groupBy`, `Map.groupBy`, Map and WeakMap `getOrInsert` and
  `getOrInsertComputed`, and Set union, intersection, difference, symmetric
  difference and relationship predicates.
- Added `Math.f16round`, `Math.sumPrecise`, `RegExp.escape` and `Error.isError`.
  Improved Error and AggregateError message, cause, branding and construction
  behavior.
- Expanded exact UTF-16 string handling for relative access, well-formedness
  checks and repair, raw strings, repetition, padding, trimming, case conversion,
  predicates, concatenation and splitting.
- Improved numeric-prefix parsing, URI encoding and decoding, and supported
  legacy string conversions while preserving ordered conversion, abrupt
  completion and checked storage behavior.

### Remaining limits

Web-platform coverage remains partial. These changes do not establish complete
ECMAScript or HTML/CSS conformance, full live-service compatibility or general
video playback. XML/XHTML byte parsing, native Custom Elements and Shadow DOM,
broader browser APIs, process isolation and other documented capabilities remain
incomplete. ChezCat still uses one Windows process with worker threads.
Historical application measurements retain their original source revisions.
See [Capabilities](docs/CAPABILITIES.md) and [Compatibility](docs/COMPATIBILITY.md).

The release process identifies the exact tagged source and delivered bytes in
`publication.json` and `SHA256SUMS`. The [release record](docs/RELEASING.md#current-verified-release)
identifies the latest verified download.

## 0.84.0-alpha.1

**Unpublished candidate.** The [tagged Windows workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47661220025)
for source `9e0746513e58c4f3e52b654c1bfed096f6f6226b` failed the normal native
test gate: 10,021 passed and 8 failed. The optimized build and publication did
not run. This tag remains unchanged and has no verified release download.

Cumulative browser changes since `v0.83.0-alpha.3`, including responsive native
controls during document processing, browser appearance improvements, and
expanded native DOM and JavaScript behavior.

### Browser responsiveness and appearance

- Native tabs run document scripts, layout and document painting on a document
  worker. Browser controls and inspectors can receive input while page work
  runs. Stop and navigation use independent cancellation, checked document
  identities and recovery of the committed page.
- Inspector, resource, media, history, clipboard and password-fill operations
  follow the document's current owner and reject retired work. Native
  authentication and vault access remain with browser-owned services.
- Browser controls use a smoother installed system font by default. Appearance
  settings offer System, Sans serif, Serif, Monospace and Original pixel, with
  staged preview, Apply/Cancel and persisted selection. Text fields, tabs,
  menus and dialogs use matching font measurements. Webpage fonts are unchanged;
  no font assets or runtime dependencies are added.
- The bookmark control now uses a prominent cat head with ears and whiskers.
  Unsaved pages show an outline; saved pages show a filled head with clear facial
  cutouts. Bookmark editing and keyboard shortcuts keep their existing behavior.

### DOM and object reflection

- Expanded native attribute operations, including `Element.toggleAttribute`,
  checked `NamedNodeMap` setters and removers, and attribute queries in supported
  initial child documents.
- Improved ordinary properties and inherited-method enumeration on
  `DOMImplementation` and `DOMParser`.
- Expanded live `HTMLCollection` and `NodeList` reflection, exact UTF-16 named
  property lookup, descriptor and Symbol handling, receiver preservation, and
  extensibility and integrity behavior.
- Extended supported Proxy and Reflect operations across descriptors, own keys,
  prototypes, extensibility, deletion and construction. Added revocable ordinary
  object proxies and improved supported Proxy behavior in object copying,
  spread/rest, JSON and `for-in`.

### Array behavior

- Expanded borrowed Array operations on functions, boxed primitive values and
  other supported non-Array receivers, including searches, callbacks,
  reductions, iterators, joining, mutation, sorting and copying.
- Improved ordinary Proxy receivers in supported Array operations, preserving
  live property checks, read/write/delete traps, sparse elements, callback order
  and observable partial mutations.
- Added or corrected `Symbol.isConcatSpreadable` and Array species handling for
  supported concatenation, slicing, mapping, filtering, flattening and splicing.
- Added borrowed `toReversed`, `toSorted`, `toSpliced` and `with` behavior for
  supported Function and primitive receivers. The checked `toReversed` and
  `with` paths also support ordinary Proxy receivers.

### Language built-ins and exact strings

- Added `Object.groupBy`, `Map.groupBy`, Map and WeakMap `getOrInsert` and
  `getOrInsertComputed`, and Set union, intersection, difference, symmetric
  difference and relationship predicates.
- Added `Math.f16round`, `Math.sumPrecise`, `RegExp.escape` and `Error.isError`.
  Improved Error and AggregateError message, cause, branding and construction
  behavior.
- Expanded exact UTF-16 string handling for relative access, well-formedness
  checks and repair, raw strings, repetition, padding, trimming, case conversion,
  predicates, concatenation and splitting.
- Improved numeric-prefix parsing, URI encoding and decoding, and supported
  legacy string conversions while preserving ordered conversion, abrupt
  completion and checked storage behavior.

### Remaining limits

Web-platform coverage remains partial. These changes do not establish complete
ECMAScript or HTML/CSS conformance, full live-service compatibility or general
video playback. XML/XHTML byte parsing, native Custom Elements and Shadow DOM,
broader browser APIs, process isolation and other documented capabilities remain
incomplete. ChezCat still uses one Windows process with worker threads.
Historical application measurements retain their original source revisions.
See [Capabilities](docs/CAPABILITIES.md) and [Compatibility](docs/COMPATIBILITY.md).

The release process identifies the exact tagged source and delivered bytes in
`publication.json` and `SHA256SUMS`. The [release record](docs/RELEASING.md#current-verified-release)
identifies the latest verified download.

## 0.83.0-alpha.3

**Verified delivery.** [v0.83.0-alpha.3](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.83.0-alpha.3) was published for source `526d6ec9c57601f03ab1df2df3374e31e657e4fa`.
The [tagged Windows workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47204058346) qualified the build and
packages. All four downloaded assets matched their SHA-256 digests, and the
extracted runtime passed startup and the original App/input journey.
[Checksums](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.83.0-alpha.3/SHA256SUMS) ·
[Asset sizes and SHA-256 values](docs/RELEASING.md#verified-0830-alpha3-assets).

Consolidated browser changes since `v0.82.0-alpha.4`, including native shell
improvements, local password management, richer forms and layout, and expanded
HTML, DOM and JavaScript behavior.

### Browser and interaction

- Refined the native toolbar, tabs, grouped menus and bundled homepage.
  The new-tab button follows the visible tabs, and address-bar zoom controls
  show the current percentage with 10-point steps and 50–300% bounds. Clicking
  the percentage restores the configured default; keyboard and menu commands
  share the same zoom behavior. The current-page bookmark control uses an
  outlined or filled ChezCat cat-star. Link clicks retain their original target
  through hover-driven style changes.
- Added a native local password manager with explicit save, update and fill
  actions. Each profile vault has an independent AES-256-GCM key protected by
  Windows current-user DPAPI. Saved-password actions require a current Windows
  account-password check; reveals expire and password clipboard writes opt out
  of Windows clipboard history and cloud synchronization.
  [Passwords](docs/PASSWORDS.md) describes the supported forms and limitations.

### Pages, forms and layout

- Expanded HTML tree construction and recovery for implied document structure,
  tables, formatting elements, lists, headings, paragraphs and selected
  fragment contexts. Named character references use the complete pinned HTML
  table. Script/raw-text and `noscript` handling retain the document's captured
  scripting mode. Parsing and serialization preserve supported template
  contents, passive SVG and exact UTF-16 text without granting inert content
  execution or network authority.
- Extended native HTML element and form-control interfaces, live collections,
  token lists, labels, ownership and exact attribute reflection. Supported
  controls now share required, custom, length, pattern and email/URL type
  validation, ordered invalid events, reset and `requestSubmit` behavior.
  Email/URL/password and other supported text inputs retain actual editing,
  dirty/default values and form data. URL validation still has the documented
  international-domain dependency.
- Added authored grid columns with fixed, percentage, intrinsic and fractional
  sizing, integer `repeat()` and `minmax()`, shared row sizing and live geometry.
  Expanded selector matching with `:is()`, `:where()`, `:scope` and relational
  `:has()` across supported styles and DOM queries. Improved CSS defaulting,
  inherited custom values, item order, text/image placement, table-cell layout
  and button background images.
- Added a bundled
  [responsive grids and contact forms workshop](pages/compatibility-workshop.html).

### Native DOM and JavaScript

- Added native TreeWalker and NodeIterator filtering/navigation across supported
  main, inert and initial blank child documents. Expanded live Range and
  StaticRange behavior, including comparisons, cloning, deletion, extraction,
  insertion, surrounding and contextual HTML fragments. Supported mutations
  update native boundaries, iterators and observers while retaining ownership
  and existing node identities.
- Added variadic parent/child mutation methods and supported state-preserving
  `moveBefore` operations. Expanded native `dataset` operations, exact names,
  enumeration, descriptors and Reflect behavior; added ProcessingInstruction
  pseudo-attributes. Unsupported owner transitions and resource-sensitive
  mutations retain their existing checks.
- Improved exact UTF-16 handling in strings, property keys, JSON, array and
  typed-array joining, token lists, event names and supported DOM text.
  Expanded original RegExp behavior with Unicode character/string properties,
  set operations, case folding, capture names, assertions/backreferences and
  scoped modifiers. These additions remain subject to the documented syntax,
  interface and resource limits.
- Expanded native event propagation and listener cleanup across supported
  document owners, including AbortSignal timeouts and dependent signals.
  Synthetic events retain their distinction from trusted input.
- Extended shared text decoding for linked scripts, stylesheets and XHR.
  XMLHttpRequest now exposes lazy ArrayBuffer and JSON responses from actual
  received bytes with stable object identity and existing request, credential,
  cancellation and navigation boundaries.

Web-platform coverage remains partial. XML/XHTML byte parsing, native Custom
Elements and Shadow DOM, full CSS layout, general Fetch/streams and broad
live-service compatibility remain incomplete. Historical application results
retain their measured source revisions; these changes do not establish new
framework or live-site results. See [Capabilities](docs/CAPABILITIES.md) and
[Compatibility](docs/COMPATIBILITY.md).

### Release qualification

- Isolated parallel App test fixtures and corrected obsolete email/URL refusal
  expectations while retaining supported-input and recovery checks.
- Split the 70,000-list retention test into bounded jobs while retaining every
  native list, checking identity after growth and keeping aggregate work within
  the original browser allowances.
- Exposed preflight, publication history, tooling controls, normal tests,
  optimized build, Windows executable checks and application journeys as
  separate workflow steps tied to the same source and verification run.
- Removed automatic full serial diagnostics from release failures. Normal
  failures remain failures; an explicit local diagnostic retry stays available.
- Batched committed-file reads and reused immutable receipt inspection within
  each history audit. Source, privacy, license, native tests, distribution and
  extracted-runtime checks remain required.

The release process identifies the exact tagged source and delivered bytes in
`publication.json` and `SHA256SUMS`. The [release record](docs/RELEASING.md#current-verified-release)
identifies the latest verified download.

## 0.83.0-alpha.2

**Delivery outcome.** The immutable tag identifies source
`d47289c2ad686008742b0d4e1e3b2265ea287bfb`. The
[Windows qualification workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47188070391)
reported 8,704 native test passes and 11 failures. Its subsequent serial
diagnostic timed out. Qualification and publication did not complete; no
alpha.2 download was published.

Consolidated browser changes since `v0.82.0-alpha.4`, including native shell
improvements, local password management, richer forms and layout, and expanded
HTML, DOM and JavaScript behavior.

### Browser and interaction

- Refined the native toolbar, tabs, grouped menus and bundled homepage.
  The new-tab button follows the visible tabs, and address-bar zoom controls
  show the current percentage with 10-point steps and 50–300% bounds. Clicking
  the percentage restores the configured default; keyboard and menu commands
  share the same zoom behavior. The current-page bookmark control uses an
  outlined or filled ChezCat cat-star. Link clicks retain their original target
  through hover-driven style changes.
- Added a native local password manager with explicit save, update and fill
  actions. Each profile vault has an independent AES-256-GCM key protected by
  Windows current-user DPAPI. Saved-password actions require a current Windows
  account-password check; reveals expire and password clipboard writes opt out
  of Windows clipboard history and cloud synchronization.
  [Passwords](docs/PASSWORDS.md) describes the supported forms and limitations.

### Pages, forms and layout

- Expanded HTML tree construction and recovery for implied document structure,
  tables, formatting elements, lists, headings, paragraphs and selected
  fragment contexts. Named character references use the complete pinned HTML
  table. Script/raw-text and `noscript` handling retain the document's captured
  scripting mode. Parsing and serialization preserve supported template
  contents, passive SVG and exact UTF-16 text without granting inert content
  execution or network authority.
- Extended native HTML element and form-control interfaces, live collections,
  token lists, labels, ownership and exact attribute reflection. Supported
  controls now share required, custom, length, pattern and email/URL type
  validation, ordered invalid events, reset and `requestSubmit` behavior.
  Email/URL/password and other supported text inputs retain actual editing,
  dirty/default values and form data. URL validation still has the documented
  international-domain dependency.
- Added authored grid columns with fixed, percentage, intrinsic and fractional
  sizing, integer `repeat()` and `minmax()`, shared row sizing and live geometry.
  Expanded selector matching with `:is()`, `:where()`, `:scope` and relational
  `:has()` across supported styles and DOM queries. Improved CSS defaulting,
  inherited custom values, item order, text/image placement, table-cell layout
  and button background images.
- Added a bundled
  [responsive grids and contact forms workshop](pages/compatibility-workshop.html).

### Native DOM and JavaScript

- Added native TreeWalker and NodeIterator filtering/navigation across supported
  main, inert and initial blank child documents. Expanded live Range and
  StaticRange behavior, including comparisons, cloning, deletion, extraction,
  insertion, surrounding and contextual HTML fragments. Supported mutations
  update native boundaries, iterators and observers while retaining ownership
  and existing node identities.
- Added variadic parent/child mutation methods and supported state-preserving
  `moveBefore` operations. Expanded native `dataset` operations, exact names,
  enumeration, descriptors and Reflect behavior; added ProcessingInstruction
  pseudo-attributes. Unsupported owner transitions and resource-sensitive
  mutations retain their existing checks.
- Improved exact UTF-16 handling in strings, property keys, JSON, array and
  typed-array joining, token lists, event names and supported DOM text.
  Expanded original RegExp behavior with Unicode character/string properties,
  set operations, case folding, capture names, assertions/backreferences and
  scoped modifiers. These additions remain subject to the documented syntax,
  interface and resource limits.
- Expanded native event propagation and listener cleanup across supported
  document owners, including AbortSignal timeouts and dependent signals.
  Synthetic events retain their distinction from trusted input.
- Extended shared text decoding for linked scripts, stylesheets and XHR.
  XMLHttpRequest now exposes lazy ArrayBuffer and JSON responses from actual
  received bytes with stable object identity and existing request, credential,
  cancellation and navigation boundaries.

Web-platform coverage remains partial. XML/XHTML byte parsing, native Custom
Elements and Shadow DOM, full CSS layout, general Fetch/streams and broad
live-service compatibility remain incomplete. Historical application results
retain their measured source revisions; these changes do not establish new
framework or live-site results. See [Capabilities](docs/CAPABILITIES.md) and
[Compatibility](docs/COMPATIBILITY.md).

### Release qualification

- Corrected the outer test-capture timeout in release qualification so it no
  longer interrupts the capture runner before its own bounded stages finish.
  Normal tests, the optimized build, Windows-resource verification, distribution
  checks and the extracted-runtime journey remain required.

The release process identifies the exact tagged source and delivered bytes in
`publication.json` and `SHA256SUMS`. The [release record](docs/RELEASING.md#current-verified-release)
identifies the latest verified download.

## 0.83.0-alpha.1

**Delivery outcome.** The immutable tag identifies source
`00d2b7d473f38220952ea1b53a38e410d0004796`. The
[Windows qualification workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47177359038)
failed when the outer test-capture process reached its 900-second timeout.
Qualification and publication did not complete; no alpha.1 download was
published. This is not a passing normal-suite or packaged-runtime result.

Consolidated browser changes since `v0.82.0-alpha.4`, including native shell
improvements, local password management, richer forms and layout, and expanded
HTML, DOM and JavaScript behavior.

### Browser and interaction

- Refined the native toolbar, tabs, grouped menus and bundled homepage.
  The new-tab button follows the visible tabs, and address-bar zoom controls
  show the current percentage with 10-point steps and 50–300% bounds. Clicking
  the percentage restores the configured default; keyboard and menu commands
  share the same zoom behavior. The current-page bookmark control uses an
  outlined or filled ChezCat cat-star. Link clicks retain their original target
  through hover-driven style changes.
- Added a native local password manager with explicit save, update and fill
  actions. Each profile vault has an independent AES-256-GCM key protected by
  Windows current-user DPAPI. Saved-password actions require a current Windows
  account-password check; reveals expire and password clipboard writes opt out
  of Windows clipboard history and cloud synchronization.
  [Passwords](docs/PASSWORDS.md) describes the supported forms and limitations.

### Pages, forms and layout

- Expanded HTML tree construction and recovery for implied document structure,
  tables, formatting elements, lists, headings, paragraphs and selected
  fragment contexts. Named character references use the complete pinned HTML
  table. Script/raw-text and `noscript` handling retain the document's captured
  scripting mode. Parsing and serialization preserve supported template
  contents, passive SVG and exact UTF-16 text without granting inert content
  execution or network authority.
- Extended native HTML element and form-control interfaces, live collections,
  token lists, labels, ownership and exact attribute reflection. Supported
  controls now share required, custom, length, pattern and email/URL type
  validation, ordered invalid events, reset and `requestSubmit` behavior.
  Email/URL/password and other supported text inputs retain actual editing,
  dirty/default values and form data. URL validation still has the documented
  international-domain dependency.
- Added authored grid columns with fixed, percentage, intrinsic and fractional
  sizing, integer `repeat()` and `minmax()`, shared row sizing and live geometry.
  Expanded selector matching with `:is()`, `:where()`, `:scope` and relational
  `:has()` across supported styles and DOM queries. Improved CSS defaulting,
  inherited custom values, item order, text/image placement, table-cell layout
  and button background images.
- Added a bundled
  [responsive grids and contact forms workshop](pages/compatibility-workshop.html).

### Native DOM and JavaScript

- Added native TreeWalker and NodeIterator filtering/navigation across supported
  main, inert and initial blank child documents. Expanded live Range and
  StaticRange behavior, including comparisons, cloning, deletion, extraction,
  insertion, surrounding and contextual HTML fragments. Supported mutations
  update native boundaries, iterators and observers while retaining ownership
  and existing node identities.
- Added variadic parent/child mutation methods and supported state-preserving
  `moveBefore` operations. Expanded native `dataset` operations, exact names,
  enumeration, descriptors and Reflect behavior; added ProcessingInstruction
  pseudo-attributes. Unsupported owner transitions and resource-sensitive
  mutations retain their existing checks.
- Improved exact UTF-16 handling in strings, property keys, JSON, array and
  typed-array joining, token lists, event names and supported DOM text.
  Expanded original RegExp behavior with Unicode character/string properties,
  set operations, case folding, capture names, assertions/backreferences and
  scoped modifiers. These additions remain subject to the documented syntax,
  interface and resource limits.
- Expanded native event propagation and listener cleanup across supported
  document owners, including AbortSignal timeouts and dependent signals.
  Synthetic events retain their distinction from trusted input.
- Extended shared text decoding for linked scripts, stylesheets and XHR.
  XMLHttpRequest now exposes lazy ArrayBuffer and JSON responses from actual
  received bytes with stable object identity and existing request, credential,
  cancellation and navigation boundaries.

Web-platform coverage remains partial. XML/XHTML byte parsing, native Custom
Elements and Shadow DOM, full CSS layout, general Fetch/streams and broad
live-service compatibility remain incomplete. Historical application results
retain their measured source revisions; these changes do not establish new
framework or live-site results. See [Capabilities](docs/CAPABILITIES.md) and
[Compatibility](docs/COMPATIBILITY.md).

The release process identifies the exact tagged source and delivered bytes in
`publication.json` and `SHA256SUMS`. The [release record](docs/RELEASING.md#current-verified-release)
identifies the latest verified download.

## 0.82.0-alpha.4

**Verified delivery.** [v0.82.0-alpha.4](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.82.0-alpha.4) was published for source `122d0b7de5988493481dc4bed168d01969eef488`. The [tagged Windows workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/45105047981) qualified the build and packages. All four downloaded assets matched their SHA-256 digests, and the extracted runtime passed startup and the original App/input journey. [Checksums](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.82.0-alpha.4/SHA256SUMS) · [Asset sizes and SHA-256 values](docs/RELEASING.md#verified-0820-alpha4-assets).

This release covers the accepted F00 requirements and native parser baseline.
The [foundation register](https://github.com/c-a-t-f-o-o-d/chezcat-browser/blob/c6b66ad2a979b84fb81ee3ada428a0d661638e42/docs/HTML_FOUNDATION_COVERAGE.json) retains the original
10,968 native case modes and the 21 browser-file groups awaiting their harness.
F01 document representation, F02 encoding and F04 tokenization are partial.

Since the alpha.3 tag, the native corpus adapter has gained a normal-suite case
for real protocol decoding, fragment parsing, serialization and malformed input.
The external runner works with both generations of the worker. The input hashes,
case catalog, expected outputs and cohort assignments are unchanged.

Large DOM workloads now reuse paid order storage for eligible leaf appends,
avoid unrelated form scans, and compare exact native string representations.
Stylesheet candidate filtering uses mandatory rightmost classes or IDs, then
runs the complete selector. Live order, origin checks, storage admission, script
execution counts and deadlines remain part of the tested contracts.

The corrected browser source integrated at
[`7e0d347`](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/7e0d347a3ef177d6487bc7feae451e4cc20a1c71).
Its normal Windows capture accepted 4,454 passes with zero failures or ignored
tests. Nine frozen original F01/F04 cases passed separately. Four capacity cases
also passed together in two constrained scheduling diagnostics. The
[release record](docs/RELEASING.md#published-baseline) identifies verified
downloads and records the earlier unsuccessful candidates.

## 0.82.0-alpha.3

**Delivery outcome.** The immutable tag identifies `ff5740d3dba4f549c854996c32e28adb592a8959`.
The [Windows qualification](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/45091960420) failed in the normal native suite.
Publication was skipped and no alpha.3 assets were delivered.

### HTML foundation baseline

F00 established the [foundation plan](https://github.com/c-a-t-f-o-o-d/chezcat-browser/blob/c6b66ad2a979b84fb81ee3ada428a0d661638e42/docs/HTML_FOUNDATION_PLAN.md), a fixed
[coverage register](https://github.com/c-a-t-f-o-o-d/chezcat-browser/blob/c6b66ad2a979b84fb81ee3ada428a0d661638e42/docs/HTML_FOUNDATION_COVERAGE.json), licensed and hashed
inputs, and an original native parser-data adapter. The recorded baseline on
`2a1e171` classified 10,968 case modes. It reported 3 passes, 3,537 failures
and 7,428 cases blocked by missing harness support. The register retains those
original outcomes. The 21 required browser-file groups still need their own
runtime enumeration and execution.

### Browser changes included in this source

- Network and local HTML and plain-text documents retain the selected decoder.
  Document encoding getters report its canonical name.
- Live class collections compare exact UTF-16 tokens and respect the current
  document mode when a root moves between documents.
- Automatic positioned paint and pointer hits follow live document order after
  reparenting. Inspector tree folding preserves the separate doctype row.
- Native prototype getters and setters allocate their callable identities on
  demand in the declaring realm. The fixed 1,024-function, one-MiB test now
  completes both child contexts, deliberate refusal, and recovery.
- HTML iframe, xmp, noembed and noframes fallback produces literal Text nodes.
  The previously failing original loaded-iframe corpus witness now passes.

The integrated source for these changes is
[`ad301ea`](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/ad301ea45eb49d217212f30a56f645531c486836).
Its tested tree passed 4,449 normal Windows tests. The one ignored test is the
separately invoked corpus adapter. All eight frozen F01 witnesses and the
original F04 iframe witness passed through that adapter. F01, F02 and F04
remain partial. The packaging record and checksums identify delivered assets
after the exact tagged build completes.

## 0.82.0-alpha.2

Consolidated JavaScript, DOM, rendering, resource and capacity improvements since
`v0.82.0-alpha.1`, integrated through
[`1de1f24`](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/1de1f24e4052fab14157c1419cb6a6e1fdbccf3c).
The immutable tag identifies `14134aba8ac2ab001c8ec13db77f68fa220b1400`.
Its normal Windows test gate failed; no alpha.2 release assets or publication
record were published. See the [release record](docs/RELEASING.md#current-release-candidate).

- Expand supported async/await expressions and control flow, generator functions
  and delegation, async iteration, computed class methods and tagged templates.
  Add BigInt primitives and width conversion, UTF-16 surrogate string handling,
  and Unicode/supplementary RegExp ranges. These remain implemented language
  subsets with the boundaries recorded in the capability matrix.
- Add real inert HTML documents and template content, attributes and selectors,
  nested clone/import/stamping, namespace-aware SVG preparation and checked
  promotion. Native mutations retain actual node identities, owner boundaries,
  edited controls and resource policies. MutationObserver records cover admitted
  child, attribute, character and content changes with deferred delivery.
- Extend genuine DOM interfaces, Range boundaries, native event families,
  session History with admitted primitive state and document messaging. Supported
  author descriptors and prototype overlays coexist with canonical native Node
  operations.
  `Node.baseURI` reads the admitted owner/document base and preserves origin,
  native branding and URL limits; it performs no fetch or navigation.
  History state does not implement `sessionStorage` or `localStorage`; Web Storage
  remains unsupported.
- Add a finite asynchronous main-document HTTP(S) text XMLHttpRequest adapter,
  including real buffered completion and progress. Original Headers/Response
  body primitives support their documented admitted paths. Global Fetch,
  preflight, streaming, broader response types and persistent storage remain
  outside these completed slices.
- Improve shared CSS sizing variables/math and viewport units, inline-flex,
  supported structural/interaction selectors, focus/hover, visibility and hit
  state, stacking/opacity, and computed presentation. Inline SVG uses supported
  CSS geometry, shared cascade and paint, including the finite local-use path.
  General CSS/SVG conformance remains incomplete.
- Add selected Canvas 2D rectangle drawing, solid colors and RGBA readback, and
  responsive-image viewport behavior. Expand the home page's test sites and
  original scenarios for exercising implemented browser features.
- Replace many independent compiler, evaluator, DOM, callback and resource count
  ceilings with checked byte storage and explicit work accounting. Iterative
  array flattening removes the former 64-level refusal. Source-backed admission
  now also covers additional compression, HTTP, image, font and media records;
  cmap12 lookup avoids a copied group array. Existing format, output, work,
  allocation and security guards remain, and the capacity inventory is unfinished.
- Add `build_dev.cmd` for incremental local iteration with scoped development
  optimization settings. Normal `Build.cmd` and the release workflow retain
  full release optimization and exact-source verification.

The selected component fixture at
[`cd0b372` / PR #416](https://github.com/c-a-t-f-o-o-d/chezcat-browser/pull/416)
exercises real import, mutation, deferred jobs, focus, icons and native controls;
it does not establish full native Custom Elements or Shadow DOM. Audited native
Node getters reduce redundant runtime bookkeeping in PR #430. One identical
depth-16 fixture measured 24.583 seconds before and 22.595 seconds after that
change; this single comparison is preliminary and is not a live-site result.

The last recorded signed-out YouTube run on
[`cad5f7c`](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/cad5f7c14a8fe8ebe2637e4c5269e84eed9697da)
still renders a skeleton and reaches a 30-second script deadline during DOM
traversal. A usable homepage/search journey and video playback remain unproved.
Later merged source and offline fixtures do not establish site acceptance.
See [capabilities](docs/CAPABILITIES.md), [compatibility](docs/COMPATIBILITY.md)
and the [release procedure](docs/RELEASING.md) for exact scope and delivery checks.

## 0.82.0-alpha.1

Shared JavaScript, DOM, native-control and rendering improvements since
`v0.81.0-alpha.3`. Measurements below retain their actual source revisions.

- Add bounded WeakMap and WeakSet, receiver-aware Reflect.get/Reflect.set, and
  ordinary-object Proxy reads, writes, membership, prototype and forwarded
  own-property queries. Canonical DOM interface inheritance and SVG identity,
  ordinary label properties and absent-attribute removal enable selected Vue
  workflows. On [`f0dc9ef`](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/f0dc9ef0bf797dc8746bf87212e8768d0bab8c87),
  the Vue 3.5.45 app mounts, accepts an edited name and two clicks, and completes
  its next-tick/timer update without recorded faults. Vue 2.7.16 passes input,
  asynchronous updates and responsive layout at 640/1280 px on
  [`1561f4d`](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/1561f4dbb3c03139a2723a2e2b2db214b3c348e1).
- Add async functions and arrows returning genuine Promises, with bounded
  `await` suspension and resumption through the Promise job queue. On
  [`c669dd9`](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/c669dd9b3618913419e621d6cac3961e31d04db8),
  both original pages paint pending, fulfilled and caught states, retain a
  rejection reason through a later handler, and each exercise one intentional
  unhandled rejection. Await positions and control-flow forms remain finite.
- Add native checkbox and textarea fragments, fresh checkbox/radio type
  assignment, defaultChecked reflection and native input interface accessors.
  Textarea and radio clones copy live values/checkedness and dirty flags, with
  defaults from their copied markup and groups following actual tree/form
  ownership. Tree changes and Reset retain neighboring edits and reject
  unsupported batches atomically.
- Add bounded ordinary Node cloning and read-only Element.outerHTML
  serialization, inert attribute-less LINK and explicitly empty TABLE fragments,
  EventListener objects with live handleEvent lookup, and genuine embedding-realm
  HTMLIFrameElement identity. Frame activation and resource mutation retain
  their existing checks.
- Improve CSS root-variable themes, equal circular background corners, uniform
  solid rounded borders, single-layer background-color clipping, calculated
  margin/padding products, and variable line-height and height. At
  [`59ed086`](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/59ed0864bfbf5c1a9c7d45cada668d2f62400629),
  the pinned Bootstrap cards have a real 24 px wide-screen gutter while the
  trusted dropdown and narrow-screen stacking continue to pass.
- Match absolute-caption intrinsic width to actual collapsed-text advances.
  On integrated [`ae148c0`](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/ae148c0263c10b2d5f3840ff5952348e17254a2e),
  the automatic caption stays on one line and the Bootstrap progress meter
  matches its 240×16 literal control at 25% and 75%, including pixels, at both
  640 and 1280 px.
- Add a real implicit single-column grid with auto rows, item stretching,
  row gaps and shared paint/hit geometry. On
  [`e11acce`](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/e11acce392d6b8c8e0deec56e8b08a7639d312f2),
  Bootstrap's action stack matches its literal control's two 160×40 rows and
  pixels. A trusted click changes the gap from 8 to 16 px and the moved link
  remains clickable. Authored track templates and general grid placement remain
  outside this slice.

On `7608f4c`, legacy jQuery 1.12.4 reaches an attribute write on a detached
element at line 4743. On `2f9fa8d`, the React 18.3.1 runtime exports load and
ReactDOM reaches a `contentEditable` read on the active element at line 58,
before the component mounts. Wider Proxy
operations, await forms, CSS transforms, rounded descendant clipping and native
control styling retain their documented limits. See [compatibility](docs/COMPATIBILITY.md)
and [capabilities](docs/CAPABILITIES.md) for source-scoped results and boundaries.

Delivery uses runtime/source ZIPs, `publication.json` and `SHA256SUMS` to identify
the final release source and bytes. Publication and downloaded-asset verification
remain separate from these source notes.

## 0.81.0-alpha.3

A consolidated source catch-up since alpha.2, including the shared browser
capabilities used by the selected Bootstrap dropdown workflow.

At integrated source
[`ec7db2f`](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/ec7db2f61cddb78c457b2966b72e1e362b89e66a),
the unchanged pinned Bootstrap 5.3.9 / Popper 2.11.8 fixture initializes at
1280 and 640 pixels. Cards form two columns at the wider viewport and stack at
the narrower one. Trusted input opens the dropdown, selects amber, updates the
visible state and closes the menu, with no recorded script fault. This is a
selected offline workflow result; broader framework and live-site support remain
unproved.

- Extend shared DOM operations with atomic DocumentFragment insertion, canonical
  Element queries, static/live NodeList iteration, sibling traversal, bounded
  selector negation and HTML disabledness, and live Node.contains ancestry.
  Ordinary-tree assignedSlot, Text construction and concrete DOM object strings
  retain genuine node identities and existing owner/realm checks.
- Extend hidden-input state, native text INPUT/BUTTON creation and reflection,
  and movement of existing checkboxes through real trees and fragments. Staged publication
  preserves edited/default values, selection, Reset, ownership and neighboring
  controls, with atomic refusal for unsupported mutations. Anchor HTTP(S) URL
  reflection retains raw attributes, effective bases and navigation guards.
- Add bounded String.prototype.concat, ordinary object-prototype access, finite
  base and Script-derived class construction, super and lexical new.target.
  Ordinary Document and dispatched base-Event properties retain their native
  access boundaries. The pinned modern jQuery app passes startup, trusted input
  and its asynchronous timer text update.
- Resolve bounded CSS custom properties for supported padding, borders,
  background, foreground and font-size values. Composite supported RGBA borders
  over the painted backdrop and honor native button padding, with actual App
  pixel, geometry and hit-target controls.
- Add live computed custom-property, overflow, position and transform readback;
  real offsetParent and parent-relative offsetLeft/offsetTop; and viewport vertical
  scroll offset access. Bounded CSS translations share cascade, layout, painting,
  clipping and input geometry, including identity transforms and containing
  blocks. Offset coordinates remain based on untransformed layout.
- Repair document-worker completion and expose development source identity in
  build information. Keep source-bound local/hosted checks and explicit resource,
  allocation, origin and ownership limits across these additions.

Earlier integrated source checkpoints:
[PR #29](https://github.com/c-a-t-f-o-o-d/chezcat-browser/pull/29),
[PR #30](https://github.com/c-a-t-f-o-o-d/chezcat-browser/pull/30),
[PR #31](https://github.com/c-a-t-f-o-o-d/chezcat-browser/pull/31),
[PR #32](https://github.com/c-a-t-f-o-o-d/chezcat-browser/pull/32),
[PR #33](https://github.com/c-a-t-f-o-o-d/chezcat-browser/pull/33) and
[PR #34](https://github.com/c-a-t-f-o-o-d/chezcat-browser/pull/34).

CSS syntax, DOM/CSSOM coverage and child-frame geometry remain finite. Transform
support covers admitted translations, including translate3d with zero z; general
rotation, scaling and 3D transforms remain unsupported. Nested element scrolling
and scrollbar widgets remain outside this slice. These results do not establish
complete modern/legacy jQuery, Vue or React support.

Versioned source notes do not establish publication. Exact-source release gates
and delivered-asset checks remain required; publication.json and SHA256SUMS
identify the eventual release source and bytes. No installer or automatic update
mechanism is added.

## 0.81.0-alpha.2

Release target: [v0.81.0-alpha.2](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.81.0-alpha.2).
This is one consolidated catch-up for the completed finite B2 milestone and the
integrated prerequisites accumulated since 0.80.0-alpha.1. A versioned source
section is not a publication claim. Delivery requires exact clean source,
normal/optimized/PE and offline gates, complete payload, an extracted-runtime
journey and downloaded-asset checks. The actual release's
publication.json and SHA256SUMS identify its source and delivered bytes.

- Correct the runtime trust-documentation link to its public source; development
  generators remain outside the runtime ZIP. Allow scoped external Cargo and
  verification storage while retaining exact-source, receipt and evidence guards.
- Complete the finite B2 tab/window and native link/context milestone. A bounded
  Session owns independent pages, history, scroll and loading state; browser-owned
  profile, download and history authorities preserve shared state and reject stale
  editor/gesture identities. Native tabs, shortcuts, real windows and tab-pinned
  inspectors use checked routes and reentrant continuations. Primary/middle link
  gestures and explicit foreground/background/window context commands consume
  genuine source-bound intents. Popup hover/leave preserves the original target;
  dragging or any held mouse button retires it. Capture generations and exact
  release envelopes refuse stale or unpaired gestures without changing ordinary
  controls, selection/bookmark drag or the existing Alt download path.
- Integrate CP1 and CP2 shared DOM/language prerequisites: stable live
  main-Document/supported Node child lists, checked borrowed slice/array-like
  apply, genuine Document Node accessors, fresh text replacement, native-created
  Comment leaves and RegExp input ToString through the original conversion path.
  Comments retain real identity/data/topology without becoming rendered Text or
  resource/selector content. No full DOM or complete library support is claimed.
- Deliver CP3's finite responsive rendering improvement. The unchanged
  JS-enabled Foundation 6.9 fixture forms two columns at 1280 and stacks at 640.
  Initial-font em media, terminal before/after stylesheet targets, explicit
  box-sizing inheritance and fractional flex fitting reuse the shared cascade
  and layout. Original App resize/zoom/geometry, independent pixels and link-hit
  checks remain. Generated-content painting and Vue initialization are separate.
- Deliver CP4 conventional select/option/optgroup fragments backed by genuine
  native controls and staged ownership. Whole-select removal/movement/reconnect
  retains identities and edited values, retires popup/focus/hit participation and
  projects connected form order/disabled state before publication. Twelve reduced
  controls include App choice/submission and active-popup retirement/reconnect.
  The unchanged W2 recheck advances to refused INPUT type=hidden mutation;
  initialization and interaction still fail.
- Deliver CP5 finite static colon object-literal prototype setters through the
  existing guarded chain. Null, ordinary objects and functions retain real
  prototype identity; primitive RHS values are evaluated once and ignored without
  coercion or an own property. Duplicate setters are early syntax errors. Ten
  language/App controls include real input and independent text pixels. One
  unchanged W3 invocation at two widths now parses the pinned Vue runtime, then
  first fails on undefined concat at 11:3613. This does not prove the later literal
  executed; Vue initialization/input/async remain failed in both configurations.
- Integrate T1's bounded dual-stack correction and the finite shared transport,
  diagnostics and trust-data work. Resolver scanning retains both families and
  preserves preference/order within explicit scan/storage/attempt limits; serial
  fallback reserves deadline time for a queued alternative family. Redirect hops
  share an absolute overall deadline. Exact-host document diagnostics and a
  pinned conservative 98-authority NSS subset retain source/policy notices and
  existing certificate, origin, cookie and request-policy checks. Blocking DNS,
  serial cancellation latency, concurrent Happy Eyeballs and broader TLS remain
  gaps; document responses do not establish site usability or challenge clearance.
- Retain the integrated B1 stylesheet/viewport slices and finite A1 About panel:
  guarded unmarked cross-origin stylesheets, real host resize/zoom media geometry,
  descriptive full product/source/build text, exact offline legal views and safe
  build-information Copy. Declared tags are publication-unverified metadata;
  captured App payload does not establish native clipboard delivery. No installer,
  release discovery or upgrade control is added.
- Retain the completed finite Media/Video and CustomEvent interface slices:
  genuine owner-realm roots and canonical controls, source/clock/frame/Promise
  lifetime, Boolean controls reflection, real constructed/legacy notification
  dispatch/cancellation and child-owner checks. Local App/input/offscreen evidence
  remains distinct from physical audio, physical desktop and public-service proof.

Checkpoint evidence is source-scoped. The B2 accepted source
[67c5d69](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/67c5d691012eeb39767e44000d9c1aeac8cdea1a)
was integrated by [PR23](https://github.com/c-a-t-f-o-o-d/chezcat-browser/pull/23).
The subsequent select checkpoint
[73f3315](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/73f3315ae23760966efb1c1e6bf8ff3e2492c6c4)
and literal checkpoint
[fb385cb](https://github.com/c-a-t-f-o-o-d/chezcat-browser/commit/fb385cb6c0b06988d55beb8c60f9f9a7cab6e431)
were integrated by [PR24](https://github.com/c-a-t-f-o-o-d/chezcat-browser/pull/24)
and [PR25](https://github.com/c-a-t-f-o-o-d/chezcat-browser/pull/25).
Recorded local/hosted offline verification applies to those checkpoints.
Separate actual Windows desktop records cover six groups at 67c5d69, six at 73f3315
and four at fb385cb. Each record is limited to its observed source/scope; none
identifies the new release binary. The bounded T1 correction was integrated by
[PR22](https://github.com/c-a-t-f-o-o-d/chezcat-browser/pull/22).

Named/script-opened contexts, wider accessibility, existing-select interior edits,
new explicit select form associations, hidden-input admission, ordinary own/legacy
`__proto__` operations, native-host prototype chains, String.prototype.concat and
broader framework support remain outside these completed slices. Wider Unicode,
CSS, storage, frames, codecs/containers and media/player APIs remain partial.
Google Search/Images/Maps are not fully supported; YouTube playback is unproved.
Installer/update work and further F6/service work remain deferred. The next
independent compatibility reduction follows this milestone's release closeout.

## 0.81.0-alpha.1 — validation candidate only

The immutable [candidate tag](https://github.com/c-a-t-f-o-o-d/chezcat-browser/tree/v0.81.0-alpha.1)
passed the normal offline gate and packaging, then failed the runtime
documentation-link check before extracted startup. No release or assets
were published. Its source and tag remain unchanged; the correction uses
0.81.0-alpha.2 with fresh exact-source delivery checks.

## 0.80.0-alpha.1

- Adopt prospective CSAPUL 1.1 with full offline native acceptance, explicit
  personal/organization source and headless commands, strict external receipts,
  same-text reuse and changed-terms checks. Decline and failed writes stop before
  browsing; source builds check acceptance without creating it. External
  substantive intake remains reports-only until its controls are verified.
- Correct startup navigation bridge replacement and preserve the original
  address/search, result/destination, one-Back and different-query input journey.
- Support visible version-zero VP8 single-vector I/P interframes and dependency
  seeking, plus constrained Matroska PCM16 synchronization. One authored video
  supports real load/pause/seek/play promises and events, decoded-frame readiness,
  source retirement and acknowledged PCM time alongside native controls.
- Extend that finite authored profile to complete HTTP(S) IVF/Matroska transfers
  selected by explicit MIME, with redirects, CORS/credentials, cookie rules, CSP,
  TLS identity checks and cancellation. Partial content remains refused.
- Paint one URL background layer on ordinary block/inline-block boxes with
  stylesheet-relative ownership, cascade, repeat/position/size, bounded loading
  and independent request/pixel/geometry checks.
- Add genuine owner-realm Event/UIEvent/MouseEvent constructors, prototypes,
  branded readonly fields and ordered dictionary conversions. Event/UIEvent
  dispatch/cancellation, legacy initialization, path copies and owner clocks use
  real stored state; native reads preserve their caller and foreign-owner denial.

Mouse dispatch/default activation and native pointer payloads,
KeyboardEvent/CustomEvent constructors, streaming/ranges, MSE, muted Matroska,
multiple players and broader HTMLMediaElement support remain unsupported. Routine
App/input/offscreen evidence and separate opt-in WinMM sample-clock checks do not
claim physical audibility, physical-desktop or live-service playback acceptance.

## 0.79.0-alpha.2

Replacement of the completed animation milestone on a clean public snapshot.
The operative CSAPUL 1.0 license is unchanged. Scope, packaging and publication
guards identify the containing source revision and preserve earlier valid grants.
Raw validation reports and private working records are excluded. No runtime
feature was added for this privacy reset. The withdrawn earlier alpha is not reused.

## 0.79.0-alpha.1 (withdrawn)

Main-Window requestAnimationFrame/cancelAnimationFrame are ordinary replaceable,
deletable and restorable operations. Saved natives retain real scheduling and
IDL conversion, receiver/realm, callback-this, microtask and cancellation behavior.
The checked queue grows on demand, preserves next-frame deferral and shares job
work with checkpoint scans. Ordinary exceptions continue; fatal work retires
callbacks and recovers at a new job. The original executable wrapper journey
checks actual text/pixels, cancellation, later frames and navigation.

Full SemVer strings and Windows numeric0,79,0,0 identify this experimental alpha.
Selected local media and ordinary navigation remain partial; no new Google/
YouTube, physical-desktop, audio-device or security-certification claim is made.
The tagged release record identifies actual build, assets and verification.

## Source import

CSAPUL 1.0 adoption and the original source import are complete. The current
public graph begins at the later snapshot documented in HISTORY_IMPORT.md;
the former initialization and imported ancestry are not retained in this graph.
Earlier valid release grants remain governed by their original terms.

## 0.78

Real JavaScript load() reuses source retirement/stable selection and actual local
video decoding without rewriting raw src/Attr identity. At that checkpoint,
script play/pause/seek and network playback remained incomplete.

## 0.77

Owner-realm base Node/Element/HTMLElement ancestry, real author Element.prototype
extensions, distinct Image ancestry and canonical EventTarget methods. Text uses
its real DOM path; Attr has no parent. Specialized interfaces remain partial.

## 0.76

Genuine standalone EventTarget construction, canonical per-realm prototypes,
receiver-checked methods and target-only synchronous dispatch.

## Earlier retained checkpoints

0.75 added detached STYLE.type metadata and Attr owner guards;0.74 measured
supported vertical scrolling areas;0.73 reflected parsed LINK URLs;0.72 added
mutable video source selection. Earlier original media, resource, language,
search-provider and navigation work is preserved in the current snapshot.
These entries do not retroactively claim broader compatibility or current live
service success. Historical version numbers are preserved.
