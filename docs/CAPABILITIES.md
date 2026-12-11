# Browser capabilities and limits

[Home](../README.md) · [Roadmap](ROADMAP.md) · [Compatibility](COMPATIBILITY.md) · [Documentation](README.md)

ChezCat implements a growing subset of the web platform. The tables below describe
supported behavior and its limits; none of these broad areas is complete.

The browser engine, networking, rendering and codecs are original Rust
implementations with no third-party production Cargo dependencies. Windows APIs
provide platform integration and output; they do not replace the browser engine
or media decoders. Reviewed data and assets retain their provenance and notices.

The current published prerelease is
[0.84.0-alpha.2](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.84.0-alpha.2),
from tagged source `6d545ccff02eef521744c9d2a94640d4be6fb502`. The tables describe
current integrated source and its remaining limitations. Source changes after
that tag are not included in the published download; the
[changelog](../CHANGELOG.md) identifies the versioned changes.
The [release record](RELEASING.md#current-verified-release) identifies the download
and its verification scope, and [Compatibility](COMPATIBILITY.md) keeps each
application result tied to the source that was actually measured.

## Browser and platform

| Area | Supported behavior | Limits |
| :--- | :--- | :--- |
| Native shell | Tabs and windows, a new-tab button after the visible tabs, tab-pinned inspectors, guarded primary/middle links, and link menus for opening a new tab/window or copying the address. Settings saves a Background/Foreground preference for new link tabs. Page menus expose history-aware Back/Forward, Reload, View source, and Stop while loading. Cursor/status hints use the displayed worker frame. Document scripts, layout and painting run on document workers so native controls and inspectors can receive input during page work; Stop and navigation retain independent cancellation and checked recovery. | One process with worker threads, not a renderer sandbox. Named contexts, script-opened windows, broader accessibility and locked-desktop presentation remain incomplete. |
| Navigation | HTTP(S) and local files, explicit URL/file intent, encoded address searches, Google/Bing/DuckDuckGo/None providers, and native session navigation. | Live results depend on the response and session. A failed navigation remains distinct from the retained page. |
| Profile and downloads | Settings, bookmarks, optional history, staged downloads, guarded local roots and memory-only cookies. The address-bar cat-head bookmark control has prominent ears and whiskers, with an outline for an unsaved page and a filled head for a saved page. | No general site storage, service workers or persistent cookies. Ordinary profile/history/download files are not encrypted vaults. |
| Browser appearance | Settings → Appearance offers System, Sans serif, Serif, Monospace and Original pixel fonts, with a staged preview and Apply/Cancel. Browser controls use matching text, caret and selection metrics; webpages keep their own fonts. | Installed font availability varies. Missing fonts fall back through the existing local font book and original pixel font. No font files are downloaded or bundled. |
| Appearance | Darker native toolbar and bundled home, grouped responsive menu, and shared color roles for existing light/dark browser preferences. | Additional named themes and theme import remain future work. Webpage darkening remains a separate opt-in setting. |
| Zoom | Address-bar minus/plus controls and a live percentage share the keyboard/menu zoom behavior. Clicking the percentage restores the configured default. | Zoom ranges from 50% to 300%, with changes in 10 percentage-point steps. |
| Local password manager | Search/add/edit/delete, explicit save/update offers, AES-256-GCM vaults with independently generated per-profile keys protected by Windows current-user DPAPI, and one-action system-password checks for reveal/copy/edit/fill. | Windows only. Conservative explicit fill supports unambiguous same-origin HTTPS POST forms; broader sign-in flows, sync, import/export, password generation and Windows Hello/PIN are not implemented. Original cryptography remains unaudited. See [Passwords](PASSWORDS.md). |
| Identity and legal information | About shows descriptive version/source/state/build kind, offline licenses and allowlisted Copy data. License acceptance supports explicit personal/organization choices, same-text reuse and refusal after changed terms, decline or write failure. | Descriptive metadata is not authentication. Local acceptance does not verify identity or organizational authority. An application capture alone does not establish OS clipboard delivery. |
| Build and delivery | Original Rust implementation with no third-party production Cargo dependencies, generated resources, pinned tools and portable ZIP delivery. | Installer, update discovery and authenticated upgrade remain planned. |
| Isolation | Checked ownership, worker retirement/cancellation, explicit foreign-function boundaries and watchdogs. | One process; no OS renderer sandbox or whole-process memory sandbox. |

## DOM and JavaScript

### Documents, identity and traversal

| Area | Supported behavior | Limits |
| :--- | :--- | :--- |
| HTML documents | Loaded and inert HTML share native structural nodes, selected tree-recovery rules, character references and script/raw-text handling. Parsing captures the document scripting mode; supported `noscript` parsing and mutation preserve literal Text or fallback markup accordingly. Supported text, tree and Range operations retain native identity and mutation observation. | Full tokenizer/tree construction, streaming and HTML conformance remain incomplete. Select separator painting and some select/option/group fragment recovery remain limited. Loaded trees retain node and depth bounds. XML/XHTML byte parsing is not implemented. |
| Script data blocks | Created main-document HTML scripts preserve exact UTF-16 text, including unpaired surrogates, in genuine Text children. Supported text replacement retains detached old-node identity and queues whole-content observer records. Data-block text participates in DOM text reads without becoming rendered content or executable source. | Created scripts still accept Text children only. Data storage does not authorize execution; dynamic inline execution, modules and full parser/markup activation remain incomplete. |
| Source decoding | Original Encoding decoders serve HTML/plain text, linked stylesheets and classic scripts. BOMs, recognized transport labels and the supported HTML meta/CSS charset rules select an encoding; documents expose their committed canonical encoding name. | Parser-triggered encoding restarts, confidence state, full MIME/XML routing and environment inheritance remain incomplete. Dynamic local-file stylesheets are refused. |
| Native DOM identity | Supported nodes, attributes and owner documents retain genuine identity through checked mutation, clone/import and selected adoption paths. Import options convert before clone construction and prohibited-node errors, preserving getter order and author effects. Supported HTML attributes preserve exact UTF-16. Native namespace and attribute-presence queries read the actual attribute list without copying values. | Raw-string support is not universal across SVG, child documents, active attributes or every native interface. Unsupported owner transitions and resource-sensitive mutations remain guarded. |
| Dataset attributes | Main-document HTML/SVG `dataset` accessors retain one native backing object and the canonical `DOMStringMap` prototype. Supported named operations and enumeration preserve exact scalar/raw UTF-16 names, native attribute order, live membership and mutation records. Definitions and `Reflect` operations retain ordered conversions, receiver behavior and committed earlier effects. Separate Symbol properties use ordinary property semantics. Dataset objects remain extensible: `Object.preventExtensions`, `Object.seal` and `Object.freeze` throw TypeError, while `Reflect.preventExtensions` returns false. | Other document/realm owners, full SVG raw-value support, MathML accessors and custom-element reactions remain incomplete. SVG unpaired-surrogate values remain refused. Generic/accessor definitions reject without attribute mutation; data definitions retain native writable/enumerable/configurable attributes. |
| Parent mutation | Supported ordinary Element and DocumentFragment trees expose `append`, `prepend` and `replaceChildren` with ordered Node/string conversion, exact UTF-16 Text nodes, duplicate-node moves and native fragment expansion. Replacement validates the source ancestry of a single moved node before either tree changes, publishes combined child-list records and updates live collections and Ranges. Represented inert Documents validate replacement root structure. Failures preserve author effects and earlier committed staging moves. | Cross-owner replacement adoption, displayed or child Document replacement, custom-element reactions and unsupported native resource interiors remain outside this subset. |
| Child mutation | Supported Element, CharacterData and DocumentType nodes expose native `before`, `after` and `replaceWith`. Ordered argument conversion precedes parent lookup; detached calls return before native construction. Viable sibling references survive receiver and neighbor moves, with actual native records and live Range updates. Self-insertion and references moved by fragment expansion retain their specified mutation and error effects. | Native ownership and resource checks remain in force. Complete child-document mutation, custom-element reactions and broader lifecycle integration remain incomplete. |
| State-preserving node moves | Native `moveBefore` moves supported Element and CharacterData nodes within one root, retaining node, editor and eligible blank-frame identities while updating observer records, live views, iterators and Ranges. Same-owner inert trees validate Document constraints. | Shadow/custom-element moving reactions, child/displayed Document moves and broader resource lifecycle support remain incomplete. |
| Processing instructions | Main and supported inert native ProcessingInstructions expose ordered pseudo-attribute reads and writes. The original XML pseudo-attribute parser decodes predefined entities and legal character references; malformed input discards the complete map. Attribute writes escape serialized data and share native CharacterData observation and live Range updates. Direct CharacterData changes and copied nodes parse their actual data independently. | XML stylesheet fetching/application, full XML byte parsing and broader child-document lifecycles remain incomplete. |
| Collections and queries | Live child, tag, class, name and namespace collections; static selector NodeLists; native token-list operations and canonical NodeList iteration/callbacks over the represented owners. Queries use the supported shared CSS selector grammar. | Complete named-property descriptors, all generic collection methods and wider owner/prototype behavior remain incomplete. Query work and result storage are bounded. |
| Markup and inert content | Native template fragments retain separate owners. Supported HTML/SVG markup getters preserve names, namespace attributes, exact DOMString escaping and current nested template contents. Supported markup replacement shares parsing and output limits, native control/title state and mutation observation. TITLE and passive scripting-enabled NOSCRIPT replacement preserve exact UTF-16; TEXTAREA replacement preserves scalar defaults and dirty edits. Template parsing uses its receiver document scripting mode. Clone/import preserves admitted identities and ownership. | Inert content does not gain fetch or execution authority. Supported BUTTON replacement is limited to plain phrasing captions. Unpaired-unit textarea defaults, complete cross-document adoption, all element lifecycles and XML parsing remain incomplete. Represented XML-shaped DOM trees do not establish XML byte parsing. |
| Traversal | Main, genuine inert and connected same-origin initial blank child Documents create TreeWalkers and NodeIterators over supported native trees. Factories retain their method realm's canonical interfaces independently of the receiver/root owner. TreeWalker supplies seven movement operations; NodeIterator supplies next/previous navigation with filtering and synchronous reference/candidate adjustment through supported removals, moves, replacements, content changes and normalization. | Broader child-document mutation/navigation/teardown, callable Proxy execution and full traversal qualification remain incomplete. Creation retains filter identity without invoking it; callbacks and mutations keep native authority/resource checks. |
| Range | Live boundaries, comparisons, exact UTF-16 stringification and supported content operations use genuine native tree/data transactions. Copies preserve selected partial ancestors and independent subtrees; extraction moves fully selected identities. Supported mutations update live boundaries, observers and iterators; StaticRange keeps fixed snapshots. Factories preserve canonical method realms independently of receiver owners. `createContextualFragment` uses the live converted context and independently bounds decoded Text, with exact UTF-16 in supported literal-text and RCDATA contexts. | Content producers remain limited to supported main/inert trees. Contextual fragments return detached main-owner results for selected ordinary HTML, passive Text-only NOSCRIPT, SVG shapes and native control subtrees. Cross-document insertion/surrounding, child content producers, broader resource/control contexts, general raw UTF-16 markup, XML parsing and full lifecycle qualification remain incomplete. Range geometry and DOM Selection remain incomplete. |
| Observation and events | Supported mutation records preserve native identity and old values through observer/Promise delivery. Event subclasses, synthetic dispatch and native input share checked targets and realms. Supported event names preserve exact UTF-16 through construction, initialization, listener matching and dispatch. After resources and Window load callbacks finish, newly loaded top-level documents dispatch a trusted pageshow with persisted false. A shown top-level document dispatches a trusted pagehide with persisted false during admitted document replacement. Inert and initial blank child trees retain their own propagation paths. Native AbortSignal timeout/dependency handling and listener cleanup preserve owner reasons, ordering and retirement. Default passive behavior follows actual target identity; explicit options retain cancellation semantics. | Not every mutation, event interface, propagation case or shadow/frame lifecycle is implemented. Child support remains limited to connected initial blank documents and their supported lifetimes. Synthetic events do not acquire trusted-input authority. |

### Language and execution

| Area | Supported behavior | Limits |
| :--- | :--- | :--- |
| Core JavaScript | Implemented object/prototype operations, functions, classes, symbols, arrays, strings, RegExp, JSON, maps/sets and weak collections, typed storage, Reflect and ordinary Proxy behavior. | Syntax and built-in coverage remain finite; modules remain incomplete. Each family has unimplemented operations and resource bounds; this is not an ECMAScript conformance claim. |
| Array receivers and results | Supported borrowed operations preserve functions, boxed primitives and ordinary Proxy receivers, live property checks, ordered callbacks and checked writes. Supported concatenation, slicing, mapping, filtering, flattening and splicing honor their implemented spreadability and species paths. | Receiver and operation coverage remains partial. Support for one borrowed method does not establish all Array methods, exotic targets or Proxy behavior. |
| Built-in collections and utilities | Object and Map grouping, Map/WeakMap insertion helpers, Set composition and relationship methods, exact iterable summation, half-precision rounding, literal RegExp escaping and genuine Error branding are implemented with their checked conversion and failure paths. | These additions do not complete their surrounding built-in families or the full language specification. |
| Exact strings and JSON | Supported DOMString and language paths distinguish raw UTF-16 from literal replacement characters. JSON parse/stringify preserves exact keys and string data, with supported reviver/replacer behavior and explicit storage/work admission. | Scalar-only native consumers retain their own limits. A successful string or JSON operation does not extend an unrelated interface's grammar. |
| Promises and async functions | Genuine Promises and jobs support selected async functions/arrows/methods, await expressions and control flow, retaining lexical state, receivers and rejection reasons. Supported generators use a separate suspension path. | Async generators and unimplemented syntax/control-flow forms remain outside the subset. Suspension storage, compilation and execution remain bounded. |
| Async iteration | Selected for-await-of loops in async functions use a lexical binding and an authored Symbol.asyncIterator, awaiting results and early closure through Promise jobs. | Synchronous iterable fallback, async generators and other binding forms remain incomplete. |
| Scheduling and animation | Function-based timeouts and intervals on the top-level Window share timer IDs and cancellation. Replaceable animation-frame operations schedule callbacks. Pinned Web Animations fixtures exercise selected style and opacity behavior. | String timers, child and worker timers, fully active time accounting, native animation timelines and compositor support remain outside this coverage. |
| History and location | Native pushState/replaceState share same-document entries with Page/App navigation, URL/base state and Back/Forward. Main-document fragment commits and same-document traversal deliver trusted popstate and queue hashchange when the fragment changes. Main-document script go/back/forward queue traversal on the same session owner, with zero-delta reload and existing POST confirmation. Entries carry auto or manual viewport scroll restoration across same-document updates, navigation and reload. Supported serializable primitives retain exact values. Active main and supported same-origin child documents expose their own Location. | Structured object/array state, exact raw fragment serialization, the full History prototype, nested persisted scroll state, cross-document history events and general child navigation remain incomplete. |

### Forms, focus and editing

| Area | Supported behavior | Limits |
| :--- | :--- | :--- |
| Native controls | Supported text/search/tel/email/URL/password/hidden inputs, checkboxes, radios, select/options, textarea, buttons and output use native state and checked form ownership. Email/URL values share sanitization, editing, dirty/default values, reset and form data; multiple-email fields trim and validate individual addresses. Supported clone/import preserves their admitted values and identities. | All HTML input states, full form collections, RadioNodeList, general reassociation and every control lifecycle are not complete. |
| Input and focus | Trusted pointer/keyboard input, editing, queued control focus, committed activeElement readback and native blur/focusout/focus/focusin events preserve editor state and current targets. | Full synchronous/reentrant focusing, arbitrary non-control focus, interactive child frames, shadow retargeting and OS/chrome focus transitions remain incomplete. |
| Validation and reset | Supported required, custom, length, pattern and email/URL type validity, native resets and requestSubmit use actual control state. A repaired valid submission clears its previous validation report even when the page handles the submission locally. Output has its noncandidate validation behavior and checked default-value reset. | Full constraint validation, all validation UI, selection APIs, every form IDL operation and child/import lifecycles remain partial. URL-field international-domain/ACE validation still requires IDNA and reports that unavailable dependency. |
| Submission | Supported GET and URL-encoded POST submission use native form data, navigation and security policy. Named controls retain checked native lookup and method-shadowing behavior. | Multipart, text/plain and dialog submission, full submission semantics and inert form submission remain incomplete. |

## Rendering and resources

| Area | Supported behavior | Limits |
| :--- | :--- | :--- |
| CSS selectors and cascade | Loaded/inline styles, supported attribute selectors and flags, root, is/where/not groups, scoped queries and relational :has() matching, inherited custom properties, finite viewport/hover media rules and live supported computed values. Scope and relative child/descendant/sibling matching share native query, style and mutation behavior. | Full CSS tokenization, escapes/namespaces, broader media grammar, shadow-tree selectors and pseudo-element generated painting remain incomplete. Successful substitution does not extend a property's grammar. |
| Layout | Finite block, inline, flex and table behavior; row-flow grids with authored fixed, percentage, intrinsic and fractional columns, integer repeat and minmax, gaps and shared row sizing; responsive sizing, supported item order/alignment, box sizing and typed calculations for selected dimensions, margins and padding. | Authored grid rows, explicit placement/spans, auto-fill/auto-fit, named lines/areas, subgrid, computed grid-track readback, anonymous preformatted grid text, broad table repairs/spans/collapsed borders, RTL/writing modes and complete flex/grid algorithms remain incomplete. |
| Text | Supported family/weight/style, sizes and line heights feed native metrics, glyph paint, wrapping and link geometry. Selected whitespace/alignment values and custom-property/defaulting behavior share the cascade. | Shaping, bidi, justification, variable axes, wider font grammar and full modern whitespace/alignment semantics remain unsupported. |
| CSSOM and geometry | Live supported computed styles, inline declaration enumeration/replacement, actual offset parents/coordinates, standard-root vertical scroll, finite visual rectangles and bounded 2D translations. | Full CSSOM/source editing, computed pseudo-elements, child renderer bindings, nested element scrolling, scrollbar widgets and wider transforms remain incomplete. |
| Painting | Software rendering provides rectangular clipping, selected rounded color backgrounds/borders, color-background clipping, group opacity, and one URL background layer on supported boxes and buttons. | Multiple image layers, broad native-control decoration, general compositing/blending and GPU acceleration remain incomplete. Root/body group opacity retains its separate limitation. |
| Resource lifecycle | Guarded parser/dynamic stylesheets, decoded images, supported responsive image reselection and font selection share owner, request and retirement checks. Failed responsive-image replacement retains the previous displayed image. | CSS imports, general stylesheet CORS, dynamic/resize font loading and cross-origin font fetching remain incomplete. |
| Canvas | Stable 2D contexts provide solid-color fillRect, clearRect, dimension reset, ImageData construction and independent RGBA8 readback. Transparent canvas backing participates in actual layout and paint. | Paths, transformations, broader drawing state, image imports, writing ImageData, encoded export, gradients/patterns and additional color spaces remain open. Backing has per-canvas pixel/axis and shared document limits. |
| SVG | A static image subset and supported genuine inline geometry, cascade and fill/stroke painting. | Complete SVG, filters/patterns, nested image resources, animation and wider text/viewport/transform behavior remain unfinished. Local references do not grant script or fetch authority. |

### Image and font formats

Format names identify supported decoder families, not every profile or encoding
option. The [image workshop](../pages/image-workshop.html) contains original
examples.

| Family | Supported coverage | Important exclusions |
| :--- | :--- | :--- |
| PNG / APNG, GIF, WebP | PNG standard depths/color types, Adam7 and transparency; GIF87a/89a; original VP8/VP8L WebP with alpha. Supported animations retain composition, disposal, timing and repeat data. | Decode/work/storage limits apply. A validated static poster may be an explicit fallback; malformed input remains an error. |
| JPEG | Original Huffman/DCT decoding, supported baseline/progressive images, grayscale/RGB/CMYK/YCCK and bounded Exif orientation. | Arithmetic/lossless/hierarchical JPEG, ICC color management and HDR output. Basic CMYK conversion is not print-profile accuracy. |
| TIFF | First classic image; supported strips/tiles, integer gray/palette/RGB/CMYK, planar/chunky layouts, PackBits/LZW/Deflate and selected CCITT/JPEG paths. | BigTIFF, additional pages, specialized samples/compression and progressive JPEG inside TIFF. |
| BMP, ICO/CUR, TGA, PCX | Original bounded bitmap/icon/legacy raster decoders with supported palette, bitfield and run-length forms. | Each keeps its format subset. CUR hotspots do not redefine native pointers. |
| QOI and Netpbm | QOI RGB/RGBA and supported PBM/PGM/PPM/PAM, including selected alpha and higher-depth conversion. | Internal output remains eight bits per RGBA channel; uncommon tuple/sample forms are refused. |
| SVG | Static image subset and the separate inline geometry/cascade/paint support above. | Full SVG and its broader resource, scripting and animation behavior. |
| TrueType / WOFF1 | Original outline parsing, metrics, grayscale rasterization, WOFF1 reconstruction and finite family/weight/style/Unicode-range selection. | WOFF2/Brotli, CFF, variable fonts, shaping and cross-origin font fetching. Missing glyphs use available fallback faces. |

The shared image entry point admits at most **32 MiB input**, **4,194,304 pixels**
per image and **16,384 pixels per axis**. Animation storage additionally retains
**256-frame** and **16,777,216-pixel** limits. Individual codecs and callers can
apply stricter work, intermediate-storage or request policies. Higher-depth samples
convert to RGBA8; color profiles and linear-light compositing remain unimplemented.
**AVIF, HEIF/HEIC and JPEG XL are not implemented.**

## Networking, trust and diagnostics

| Area | Supported behavior | Limits |
| :--- | :--- | :--- |
| Transport | Original HTTP/TLS/certificate handling, redirects, decompression, workers and timings; bounded serial dual-stack fallback. Certificate path selection accepts supported issuer candidates in arbitrary order after the leaf, tries alternatives, and validates the selected path against explicit trust roots. | Protocol/parser/chain gaps remain; missing intermediates are not retrieved through AIA. OS DNS can block; there is no concurrent Happy Eyeballs. |
| Trust | Reviewed conservative 98-authority Mozilla NSS subset, or explicit PEM replacement under the shared 1,024-root capacity. | No OS-store discovery, automatic root updates, revocation/CT, full Firefox policy or security certification. |
| Request policy | Original hostname for TLS/Host/origin, with per-hop CSP, cookie, credential, mixed-content, MIME and response-policy checks. | A successful response does not establish a usable website or clearance through a service challenge. |
| XMLHttpRequest | Main-document asynchronous HTTP(S), admitted text/binary request bodies, uncached CORS preflight, early filtered final headers, bounded progress and partial text for admitted identity-coded response bodies, text/ArrayBuffer/JSON/inert HTML Document responses, abort, active timeout updates measured from the start of the request, and generation/navigation cancellation. Body completion uses a bounded buffer. Typed responses retain their native object identity. HTML responses leave scripts and subresources inactive. JSON decoding uses UTF-8 independently of MIME charset. | Remaining work includes incremental upload and compressed response progress, synchronous and child requests, Blob/FormData/Document request bodies, and Blob and XML Document responses. Existing TLS, cookies, CSP/CORS and credentials govern transport. |
| Headers, Request and Response | Native header values, HTTP(S) Request construction with guarded headers and dependent abort signals, and native Body consumption and default readers. The main window supports same-origin GET and HEAD Fetch with explicit referrer suppression. POST, PUT, PATCH, DELETE and OPTIONS accept buffered string, URLSearchParams and binary bodies in Fetch's cors mode under the same destination and referrer restrictions. Supported identity-coded responses deliver bytes to default readers before completion. Fetch abort propagates to a pending request or to its delivered Body. | Other methods, request modes and contexts, streaming uploads, progressive decoded delivery for compressed responses, BYOB readers, custom stream sources, Blob/FormData bodies, non-HTTP(S) URL records, and service-worker requests remain unfinished. |
| Diagnostics | Document-only diagnose mode, optional exact-host restrictions before DNS, phase/timing evidence and escaped bounded metadata. | Diagnostic results retain their actual document, source and session scope; they do not establish complete site interaction. |

<a id="remaining-capacity-correction"></a>

### Resource limits

Checked bytes, retained storage, work, deadlines, cancellation, ownership and
native-stack headroom govern supported operations. A capacity refusal is distinct
from a format or feature being unsupported. Mutations retain their documented
atomicity and recovery behavior; author callbacks may have effects before a later
native refusal.

Limits differ by consumer. For example, loaded HTML has a 262,144-node and
128-open-element bound; local HTML keeps a 32 MiB encoded/decoded allowance, while
network document text has a 2 MiB decoded allowance. Canvas uses up to 4,194,304
pixels per backing, a 16,384-pixel side limit and a shared 64 MiB document allowance.
These are individual admission policies, not a whole-process memory guarantee.
The removal of a record-count ceiling does not remove byte, work, format or
security checks.

## Media

| Area | Supported behavior | Limits |
| :--- | :--- | :--- |
| Formats | Local IVF/VP8 visible fixed-canvas version-zero single-motion-vector I/P frames, PCM and constrained Matroska audio/video. | SPLITMV, hidden/nonzero-version interframes, WebM/Opus/Vorbis and general codec support remain absent. |
| Authored playback | One supported player, native controls, source/load lifecycle, script play/pause/seek and promises tied to actual decoded output. | Multiple players, MSE, streaming/ranges, muted Matroska and complete HTMLMediaElement behavior remain incomplete. |
| Network playback | Complete bounded HTTP(S) IVF/Matroska responses selected by MIME and explicit authored CORS/credential modes. | Unmarked foreign playback, general Fetch/CORS and ordinary YouTube/service playback are not established. |
| Native interfaces | Genuine owner-realm media/video roots, constants, supported accessors and controls reflection. Hiding/restoring controls preserves the source, clock, frames, seek and play promises. | Video dimensions, dynamic crossOrigin, extra/child players and wider APIs remain incomplete. Offscreen checks do not establish physical input or audible output. |

## Evidence boundaries

Model checks establish their conversion, ownership, queue and lifetime cases.
Application journeys add actual input, state, layout, hit targets and decoded
pixels. Pinned libraries establish only their measured version and workload;
reference captures establish only the stages actually compared. Release checks
establish the named source and delivered bytes. Physical devices and live services
require their own observations.

The [compatibility record](COMPATIBILITY.md) separates these scopes and retains
measured revisions. [Feature contracts](FEATURE_CONTRACTS.md) summarizes lasting
behavior and security commitments. The [roadmap](ROADMAP.md) describes the broader
capability sequence.
