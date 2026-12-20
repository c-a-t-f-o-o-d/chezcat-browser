# Feature contracts

[Home](../README.md) · [Roadmap](ROADMAP.md) · [Capabilities](CAPABILITIES.md) · [Compatibility](COMPATIBILITY.md)

This page summarizes ChezCat's behavior and security requirements, including
normal operation, errors, lifecycle transitions and resource boundaries.

A contract is not a claim of complete implementation.
[Capabilities](CAPABILITIES.md) describes supported subsets and exclusions;
[Compatibility](COMPATIBILITY.md) records what an exact workload actually did.
Planned installation and update features below remain planned.
Accepted milestones retain the [release requirements](RELEASING.md).

## Shared commitments

Supported operations use genuine native state, identity and ownership. Saved
methods and accessors must retain their receiver, realm and current-origin
checks. Author overrides, conversions and callbacks keep their specified order
and effects; native state must not be fabricated to make an application pass.

Requests and resource reuse retain destination, redirect, CSP, mixed-content,
cookie, credential, MIME and response-policy checks. An API or format addition
does not grant unrelated network or local-file authority. Replacement, removal,
Stop and navigation retire the correct resource; stale completions cannot regain
the authority of a later owner.

Checked storage, copy/work limits, deadlines and cancellation apply before
publication where the contract requires atomicity. Refusal must preserve the
specified existing state and allow recovery. Visible behavior is measured through
actual layout, pixels, input and hit ownership. A model check, successful response
or lack of script errors alone does not establish a working page.

## Platform requirements

The required [platform targets](ROADMAP.md#language-rendering-and-platform-priorities)
follow these contracts as support is added. Standards versions, observable
behavior and interoperability requirements must be identified and verified;
these contracts do not establish current API availability.

| Area | Required behavior |
| :--- | :--- |
| **Language and native bindings** | Syntax, built-ins and browser interfaces preserve observable conversion order, exceptions, property descriptors, receiver checks, realms and asynchronous ordering. Locale-sensitive operations use identified Unicode and locale data. |
| **Documents and components** | Parsing, mutation, serialization and component lifecycles preserve document ownership, namespaces, live state and resource authority across HTML, XHTML and supported fragment contexts. |
| **Text, layout and graphics** | Shaping, bidirectional text, layout, paint, scrolling and exposed geometry agree on the same content and coordinate spaces. Format and graphics support uses original implementations with explicit resource and error handling. |
| **Compute and GPU APIs** | WebAssembly, shared-memory execution and GPU APIs preserve validation, memory ownership, scheduling and isolation requirements. Resource failure and device/context loss have explicit recovery behavior. |
| **Media, capture and real-time communication** | Playback, recording, capture and real-time communication preserve stream and track lifetimes, timestamps, clock synchronization, cancellation and error handling. Permissions, visible capture state and revocation govern device use. Codecs remain original implementations. |
| **Storage and communication** | Origin, permissions, quotas and lifetime govern persistence, caches, workers and messages. Transactions, cancellation and shutdown preserve the specified state and prevent stale work from crossing owner boundaries. |
| **Accessibility and interaction** | Native semantics, accessible names, roles, states and relationships reflect the current document. Keyboard focus, IME composition, editing, bidirectional selection, clipboard, drag-and-drop, speech and platform accessibility operations remain consistent with document state, rendered content and user input. |
| **Device and browser integration** | Device access, authentication, immersive sessions, payments, file selection, printing, downloads and session recovery preserve permissions, required user activation, origin ownership, lifecycle and failure behavior. Inspection and automation preserve the browser's access boundaries. |
| **Security and isolation** | Origin checks, request policy, permissions, cryptographic validation and process boundaries preserve their own failure behavior. Adding an API does not bypass an existing trust boundary. |

Native device I/O and presentation retain their defined platform boundaries;
codec implementation is not delegated to operating-system media frameworks.
Encrypted media retains explicit key-system, session, license and failure
contracts. Key-system support and service compatibility require separate
verification under the same original-implementation constraints.

## Contract directory

The identifiers below remain stable for existing links. They summarize enduring
requirements rather than every later native-interface increment.

<a id="t1--shared-tlstrust-and-data-coverage-baseline"></a>
<a id="t1"></a>

### T1 — Shared TLS/trust and data coverage

Original TLS/X.509 identity and path validation remain authoritative: hostname/SAN,
validity, signatures, CA/usage/path and critical constraints retain their checks.
Peer-certificate ordering after the leaf does not establish trust: the verifier
constructs and validates a path to an explicitly configured root. Unused
certificates and alternate issuers do not weaken the selected path's checks.
The original hostname remains authoritative for TLS, HTTP Host, URLs, origins and
cookies even when address-family fallback selects a different socket address.

The default trust data is the reviewed conservative subset of 98 Mozilla NSS
authorities. Exact source, selection policy and notices remain part of its
provenance. Restricted or unsupported authorities must not become unrestricted
trust. Custom PEM stores replace the default, deduplicate exact certificates and
fail closed on unsupported entries under the shared 1,024-root capacity.

Bounded serial dual-stack fallback, per-hop and overall request limits,
cancellation and redacted diagnostics retain their explicit limits. Blocking
OS DNS is not a strict process wall-clock guarantee. There is no implied OS-store
lookup, automatic root update, revocation/CT, full Firefox policy or certification.
Document diagnostics do not establish challenge clearance or site usability.

### Documents, styles and native identity

| Contract | Required behavior |
| :--- | :--- |
| <a id="b1--ordinary-unmarked-external-stylesheets"></a><a id="b1"></a>**B1 — External stylesheets** | Parser and dynamic sheets use guarded requests, final-response URL ownership and complete decoded-source accounting. Source changes and retirement reject stale completion. Applying foreign CSS does not expose its source or grant general stylesheet CORS. |
| <a id="b1a--finite-viewport-media-rules"></a><a id="b1a"></a>**B1a — Viewport media rules** | Supported media conditions use the actual CSS viewport and declared input profile, preserve cascade order and stylesheet ownership, and admit the whole sheet before publication. Unsupported conditions do not grant rules. |
| <a id="cp1--real-collections-calls-and-node-identity"></a><a id="cp1"></a>**CP1 — Collections and Node identity** | Live collections and checked array-like calls retain actual node identity, mutation behavior and access authority. |
| <a id="cp2--genuine-comment-and-native-regexp-input-conversion"></a><a id="cp2"></a>**CP2 — Comment and RegExp conversion** | Comment objects retain native state; RegExp input conversion preserves its required order, abrupt effects and receiver behavior. |
| <a id="cp8--genuine-nodegetrootnode-over-ordinary-trees"></a><a id="cp8"></a>**CP8 — Node roots** | getRootNode follows real supported tree roots, options conversion, borrowing and access checks. |
| <a id="cp7--finite-hidden-input-admission-and-native-form-state"></a><a id="cp7"></a>**CP7 — Hidden inputs** | Supported hidden controls preserve native values, tree/form ownership and atomic refusal. |
| <a id="cp6--bounded-stringprototypeconcat"></a><a id="cp6"></a>**CP6 — String concatenation** | Generic ordered conversion, owner realms, failures and checked work accounting apply to the actual concatenation operation. |
| <a id="cp5--finite-object-literal-prototype-setter"></a><a id="cp5"></a>**CP5 — Literal prototype setter** | Supported static object-literal prototype syntax retains its semantics and required early errors. |
| <a id="cp4--conventional-select-fragments-and-native-ownership"></a><a id="cp4"></a>**CP4 — Select fragments** | Select/option staging, moves and retained state preserve native ownership without partial publication after refusal. |
| <a id="cp3--responsive-stylesheet-to-layout-behavior"></a><a id="cp3"></a>**CP3 — Responsive layout** | Supported media lengths, box-sizing and fractional flex layout must reach actual geometry, paint and hit targets. |

### Browser and delivery

| Contract | Required behavior |
| :--- | :--- |
| <a id="b2--finite-tabs-link-context-and-new-windows"></a><a id="b2"></a>**B2 — Tabs and windows** | Shared authorities, tab/window identity, input routing and retirement remain correct across supported link and page menus. Modal completion retains its original tab/document; unavailable history commands and stale contexts cannot rebind to a new page. Copying a link reflects its resolved address without executing its navigation or download. Saved new-tab focus applies to supported link-opening gestures. |
| **Browser appearance** | Font choices preview within the Settings draft and become the saved browser preference only after successful Apply. Cancel, stale drafts and failed saves preserve committed preferences. Browser text and input geometry share the selected font; authored page fonts and password disclosure authority remain separate. Installed font data is parsed and painted by the original engine, without distributing font files. |
| **Local passwords** | Vault keys are generated independently for each new profile vault and protected for the current Windows account. Saved records and metadata are authenticated and encrypted on disk. Revealing, copying, editing and filling require a successful system-password check bound to the original tab, panel, entry and action. Cancellation, stale ownership, changed files and failed protection do not authorize disclosure or replace an unreadable vault. Save requires explicit consent; fill requires exact origin and revalidated native form identity. |
| <a id="a1--about-and-running-build-identity"></a><a id="a1"></a>**A1 — About and build identity** | Native About, exact legal views and safe descriptive metadata identify the running build without presenting metadata as authentication. |
| <a id="i1--one-windows-installation-package"></a><a id="i1"></a>**I1 — Windows installer — planned** | A per-user installation package must preserve user data and retain its specified recovery behavior. |
| <a id="u1--opt-in-published-release-discovery"></a><a id="u1"></a>**U1 — Release discovery — planned** | Startup discovery is opt-in, with manual checks and zero network contact while the startup setting is OFF. |
| <a id="u2--explicitly-approved-authenticated-upgrade"></a><a id="u2"></a>**U2 — Upgrade — planned** | Upgrade requires authenticity verification, explicit approval and recoverable replacement. |

### Navigation, animation and media

| Contract | Required behavior |
| :--- | :--- |
| <a id="f1--replaceable-animation-frame-operations"></a><a id="f1"></a>**F1 — Animation frames** | Supported callbacks schedule and cancel through the real operation even when author code replaces exposed properties. |
| <a id="f2--navigation-providers-and-session-history"></a><a id="f2"></a>**F2 — Navigation and history** | Address input, provider results, destination navigation and Back retain actual request and session-history semantics. |
| <a id="f3--script-controlled-supported-local-video"></a><a id="f3"></a>**F3 — Local video** | Supported playback uses genuine operations, promises, time and decoded frames rather than simulated state. |
| <a id="f4--network-media-transaction"></a><a id="f4"></a>**F4 — Network media** | Complete bounded transfers retain TLS, authored CORS/credential policy and source replacement/retirement rules. |
| <a id="f5--bounded-vp8-dependencies-with-existing-pcm-synchronization"></a><a id="f5"></a>**F5 — VP8 and PCM synchronization** | Supported finite interframes retain independent references and synchronize against acknowledged audio progress. |
| <a id="c1--a-css-image-path-through-the-shared-renderer"></a><a id="c1"></a>**C1 — CSS images** | The supported single URL background layer uses the shared resource policy, layout and painting lifecycle. |
| <a id="f6--staged-authored-page-and-media-integration"></a><a id="f6"></a>**F6 — Authored page/media integration** | Supported composition must preserve the agreed page/media interactions and existing negative cases. Deferred broader scope is not completed by a finite integration fixture. |

## Scope and evidence

These commitments apply alongside the explicit supported subsets and refusals in
[Capabilities](CAPABILITIES.md). Later language, DOM, CSS and resource additions
retain the same native-state, lifetime and security principles. Native Custom
Elements, Shadow DOM, installation, upgrades, GPU acceleration or isolation are
not established merely by appearing in the [roadmap](ROADMAP.md).

Historical measurements keep their original source, inputs and limits. A prior
pass does not qualify a changed implementation, and a source-level feature does
not establish a live-service result. Public release claims must identify the
actual verified source and delivered assets.

## Collapsed text with preserved line breaks

`white-space: pre-line` inherits through inline content. Spaces and tabs collapse,
segment breaks force lines, and ordinary words retain normal wrapping. CRLF in
DOM text produces one break without rewriting the stored text. Intrinsic text
widths use the longest collapsed line. This horizontal text behavior does not
establish complete CSS Text support or vertical-writing conformance.

Horizontal preserved text supports inherited `tab-size` numbers and represented px, em, rem, pt and pc lengths. The default interval is eight spaces. Tab stops follow the inline position from the line start; zero intervals remove preserved tabs. Font-relative lengths compute before inheritance. Percentage and unrepresented length grammar remain unsupported. Supported cross-fragment preferred tab sizing is described below; incompatible intervals, phases and unsupported mixed contexts retain partial composition.

`break-spaces` retains a distinct whitespace mode for horizontal preserved text. Its per-text-fragment minimum intrinsic widths include the preserved space or tab before each wrap opportunity, including terminal and whitespace-only fragments. Cross-fragment preserved intrinsic sizing and broader CSS Text conformance remain incomplete.

In ASCII-only text fragments, horizontal `pre-wrap` and `break-spaces` keep ordinary unbroken words intact. Preserved spaces and tabs permit wrapping after a sequence in `pre-wrap`, and after each character in `break-spaces`. The latter keeps overflowing first whitespace with its preceding word. Whitespace opportunities survive adjacent inline text boundaries. Non-ASCII text fragments retain their previous character-based wrapping. Full Unicode line breaking and retroactive word movement across text fragments remain incomplete. Supported pre-wrap hanging-space alignment is described below.

Horizontal `pre-wrap` trailing spaces and tabs retain their logical text and selection advances while hanging for center/right line alignment. Before a forced break only the overflowing advance hangs. Nonzero inline edges block hanging. This alignment increment does not complete intrinsic hanging sizing, bidi or vertical text behavior.

Preferred intrinsic widths preserve first, middle and last line contributions through horizontal preserved-text inline fragments. Only boundary lines join adjacent inline content; the longest middle line remains independent. This increment does not complete minimum-content word composition, cross-fragment tab phase or intrinsic hanging sizing.

Preserved ASCII preferred intrinsic text widths use continuous font advances with the same forced-break, tab and bounded-run shaping boundaries as placement. Original fractional-metric fixtures cover spaces, forced lines, tabs, neighboring inlines and run boundaries. Minimum-content word composition, cross-fragment tab phase, intrinsic hanging sizing and full Unicode shaping remain partial.

Tab-size accepts the represented viewport lengths and guarded length-valued calc() arithmetic, rejects percentage-bearing lengths, and computes inherited lengths in the defining font/viewport context. A missing viewport remains unresolved rather than becoming a fabricated zero interval. Existing typed arithmetic budgets and nonnegative range rules remain. Unsupported arithmetic operations, unsupported units and full text decomposition remain partial.

Tab-size represented calc() arithmetic preserves a number result as an inherited space count and a length result as a computed length. The shared typed evaluator is called once, with the existing byte, work and copy guards; negative arithmetic results clamp to zero in this nonnegative context. Other length properties retain their length-only grammar. Full arithmetic, length-unit and whitespace decomposition coverage remains partial.

White-space accepts collapse/wrap component spellings that map to its represented collapse/wrap modes, in either component order, including preserve nowrap and wrap preserve. Omitted trimming remains none. Existing declaration validation, inheritance and variable failure handling share the mapping; duplicate/conflicting tokens and candidate-only collapse modes remain unsupported. Other trimming behavior and combinations requiring additional layout modes remain partial; supported standalone longhands are described below.

White-space also accepts an explicit none trim component in any component order for those represented modes; none alone selects the initial collapse/wrap behavior. It preserves the existing no-trim layout rather than introducing a trim operation. Duplicate trim components, legacy keyword combinations and modes requiring additional layout state remain unsupported. Other trimming behavior remains partial.

Unitless line-height preserves finite nonnegative factors through the existing f32 representation, including factors above twenty, across literal, variable and font-shorthand declarations. Numbers inherit as numbers and use each element font size. Existing finite-value validation and layout geometry/resource guards remain. Full fallback-font metrics, advanced baseline alignment and complete line-box coverage remain partial. Supported signed leading and inline strut contributions are described below.

Line-height normal remains a computed keyword through initial values, inheritance and font shorthand instead of becoming a numeric 1.5 factor. Native line construction uses the existing selected font line metrics, with the existing bitmap fallback when no font is available; numeric factors remain distinct. Original fixtures cover keyword identity and first-font spacing at multiple sizes and zoom levels. Full fallback-font participation and advanced baseline alignment remain partial; supported inline strut contributions are described below.

Native inline flows retain their containing block line-height minimum across occupied lines and forced breaks, including when descendant text has a smaller font or line-height. Each nested formatting context uses its own style; larger descendants can still expand a line and empty phantom lines add no height. The root first-font ascent/descent floor now positions occupied-line baselines, including positive half-leading; explicit line-height text contributes first-font bounds while retaining actual glyph metrics for paint, and normal text retains the admitted glyph/root metric envelope. An odd extra pixel is placed below the baseline. Standalone block images exclude the current inline strut and restore it for following text. Original bitmap/native-font, zoom, forced/soft/phantom-line and nested-context fixtures cover this behavior. Full fallback-font participation and advanced baseline alignment remain partial. Supported signed leading and descendant inline struts are described below.

White-space accepts preserve-breaks nowrap in either component order, with optional explicit none trimming. It collapses horizontal spaces while preserving forced segment breaks, prevents soft word and atomic-inline wrapping, and uses forced-line widths for the existing intrinsic sizing paths. Shared cascade and authored declaration handling retain the new mode. Other combinations and full whitespace decomposition remain partial.

White-space also accepts break-spaces nowrap in either component order, with optional explicit none trimming. Preserved spaces, tabs and terminal spacing retain their width without hanging; forced breaks remain and soft word/atomic-inline wrapping is disabled. Existing intrinsic sizing keeps composed forced-line widths unbreakable in this mode and in pre, including across inline descendants, without overriding independent flex/grid/table intrinsic sizing. Full decomposition and existing mixed-mode intrinsic/grid limitations remain partial.

Native standalone block-level image placement bypasses the containing inline line-height minimum; the surrounding inline flow retains its minimum for subsequent text. Original decoded-image geometry, paint and link controls remain in place. Form-control replacement paths remain outside this correction.

Standalone `white-space-collapse` accepts `collapse`, `preserve`, `preserve-breaks`, and `break-spaces` in the native stylesheet and inline-attribute cascade. It changes only the collapse component of the represented whitespace mode, including inherited, initial, unset, variable, and priority processing; the current wrap component remains intact. Original fixtures compare its native text and intrinsic geometry with equivalent shorthand modes. Candidate-only `discard` and `preserve-spaces` remain unsupported. Full shorthand decomposition remains incomplete; supported inline and computed longhand interfaces are described below.

Standalone `text-wrap-mode: wrap | nowrap` now selects native soft wrapping independently of the four represented whitespace-collapse modes. Cascade, component inheritance/defaulting, variables, and priority compose with `white-space` and `white-space-collapse`; forced breaks and existing break opportunities retain their mode behavior. Original native fixtures cover text, atomic content, and intrinsic sizing at two zooms. Advanced text-wrap styles, the text-wrap shorthand and full whitespace decomposition remain partial; supported inline and computed longhand interfaces are described below.

`getComputedStyle(element)` exposes live, read-only `whiteSpaceCollapse` and `textWrapMode` attributes and their CSS property names through `getPropertyValue`. Values come from the shared native cascade snapshot, including inherited values, variable winners, and later class/attribute changes; no second style resolver is used. Existing target connectivity, snapshot completeness, ownership, and work/copy budgets remain authoritative. Full whitespace shorthand decomposition and advanced wrapping obligations remain partial.

Inline CSS declarations expose the admitted `white-space-collapse` and `text-wrap-mode` longhands through attributes, property methods and declaration indices. Specified readback shares native value validation, preserves variable names, and follows declaration priority. Invalid longhand assignments preserve the existing declaration. Native computed readback and wrapping consume the resulting cascade. Full whitespace shorthand decomposition, advanced wrap styles and trimming remain partial.

Read-only computed `tabSize` and `getPropertyValue("tab-size")` expose the native cascade's number or resolved absolute pixel length, including inherited computed lengths. Saved declarations remain live across supported stylesheet, class, custom-property and font changes. Snapshot completeness, connectivity, owner and work/copy guards remain required; unresolved native lengths and unavailable font/variable dependencies refuse readback, including inherited unavailable values. Independent number and absolute-length declarations can recover. Broader whitespace CSSOM/shorthand behavior remains partial.

Native `tab-size` declaration names, priorities, values and variable substitutions recognize CSS whitespace only. Non-CSS whitespace remains part of the token and cannot turn an invalid literal, keyword or arithmetic expression into a valid tab interval. Existing resource-refusal and computed-value availability boundaries still apply.

Inline `tabSize` / `tab-size` supports native number, length, arithmetic, variable and defaulting declarations through the live CSS declaration bridge, including priority, indexed enumeration and removal. Literal numbers use normalized specified text; variable references preserve custom-property case. Native computed availability and actual tab placement remain the consumers. Broader whitespace shorthand/trim and complete CSS arithmetic serialization remain partial.

Numeric tab intervals use the nearest native block container's existing space metric in preserved placement and intrinsic measurement, including mixed-font inline descendants and atomic inline containers. Explicit length intervals and the text-font minimum tab gap retain their existing behavior. Additional letter/word spacing and broader text-layout coverage remain separate.

Native and inline `white-space` declaration names, values, priorities and variable substitutions preserve CSS whitespace boundaries. Non-CSS whitespace cannot repair an invalid token; invalid inline literals preserve the existing declaration. The admitted native modes, live computed consumers, resource guards and partial shorthand/trim coverage remain unchanged.

Read-only computed `whiteSpace` and `getPropertyValue("white-space")` serialize the eight represented native collapse/wrap states from the same live presentation snapshot as their components. Legacy equivalent modes use their short keywords; the two represented nowrap combinations retain explicit component text. Class, inline, variable and inheritance changes remain live. Existing connectivity, read-only, snapshot and work/copy refusal boundaries apply; advanced trim and complete shorthand decomposition remain partial.

Literal `tab-size` physical lengths in `in`, `cm`, `mm` and `q` use fixed CSS absolute-unit ratios and compute to pixels before inheritance. Inline specified units normalize case; native computed readback and tab placement use the same admitted absolute interval. Existing literal magnitude, nonnegative, token-boundary and resource guards remain. Broader length grammar and complete arithmetic coverage remain partial.

The tab-size arithmetic evaluator also admits in, cm, mm and q into its existing pixel coefficient. This admission is scoped to tab-size; other length consumers retain their current grammar. Existing typed arithmetic, percentage rejection, work/storage charging and magnitude bounds remain in effect.

Collapsing normal/pre-line text preserves uninterrupted ASCII letter/digit words as overflow when they exceed a line. Represented whitespace opportunities still move the following word, and storage runs remain bounded without adding line breaks. Punctuation, Unicode opportunities and cross-fragment word construction remain partial.

Adjacent ASCII letter/digit fragments across inline markup keep word continuity when no collapsed space, preserved opportunity or atomic boundary intervenes. Existing real opportunities remain active. Retroactive whole-word movement across fragments, punctuation and Unicode classification remain partial.

Collapsed space placement and intrinsic joins retain the surviving first space font advance across inline style boundaries. Later collapsed spaces do not replace that metric; real wraps and forced breaks still trim the pending gap, and atomic consumers use the same retained advance. Native shaping, resource and geometry bounds remain in effect.

A pending collapsed space retains its owner advance when visible preserved text follows it, including preserved spaces and tabs. Empty preserved text consumes no pending gap; a leading forced break trims it. Selected intrinsic joins and native placement agree on this transition. Broader mixed-mode wrap-opportunity ownership and Unicode line breaking remain partial.

ASCII alphanumeric word minima join across transparent inline markup, including nested and empty wrappers. Collapsed and pre-wrap text carry boundary-word prefix/suffix advances; break-spaces also attaches its first preserved space or tab to the preceding minimum fragment. Native flex/grid automatic minima retain these joins while authored constraints, real whitespace, forced breaks, independent boxes and decorated/resized mixed wrappers retain their boundaries. Punctuation/Unicode word joins and broader line breaking remain partial.

ASCII pre, pre-wrap and break-spaces (including nowrap) preferred sizing translates preserved tab contributions to the preceding inline origin, including earlier spaces or punctuation and transparent nested prefixes. Multiple tabs share this correction when each later nonzero native interval divides the first nonzero interval; zero-width tabs preserve it, including before that first effective stop. After the first aligned stop, these later stops retain the same phase. Nonnegative inline margins also preserve preferred tab phases, including a known first forced line: the leading margin participates in the first-tab origin, and the trailing margin remains part of the outer contribution. Horizontal margins still split minimum-content word summaries. For an admitted tab fragment, a positive leading margin also bounds the old minimum contribution by its translated own-origin maximum, with leading/trailing edges on the first/last forced lines respectively; the underlying word and boundary-minimum producers remain unchanged. The bounded negative trailing-margin cases described below preserve admitted preferred phases; negative leading origins and unsupported margin combinations retain their previous approximation. Native interval/threshold metrics are reused in the existing traversal, independently of minimum-content word summaries. The first forced line also retains compatible earlier tab phases through transparent nested wrappers and explicit breaks, including a tabbed prefix followed by a known tab-free first line even when later forced lines contain tabs. First-line metadata captured before a forced break remains independent of a formfeed on a later line. With fixed bitmap fallback advances, Unicode text and formfeed also use these preferred tab-phase summaries; Native-font Unicode and formfeed in pre and break-spaces nowrap use continuous native advances with placement-matched UTF8 run boundaries for these summaries; ASCII formfeed in pre-wrap and break-spaces also shares the placement-matched preferred tab summaries without changing wrapping opportunities or minimum-content producers; Unicode wrapping opportunities retain their previous approximation. Unicode word/grapheme behavior and boundary-word minima are unchanged. Unknown or incompatible mixed forced-line phases, incompatible nonzero intervals, native Unicode or formfeed beyond the whole-node shaping ceiling and decorated/resized mixed wrappers retain partial preferred-width composition.

Native nonnormal line-height uses its authored nonnegative height, including zero, with signed half-leading around first-font metrics. Short line contributions preserve actual glyph ink, caret advances and link geometry; larger containing roots and participating inline atoms can expand the line. Empty forced zero-height lines add no pixel, while phantom lines remain absent. Unloaded-image placeholders retain their existing content-font minimum and aspect-ratio sizing. Normal glyph metrics and existing resource guards remain. Full fallback-font participation, vertical writing and advanced baseline alignment remain partial; supported empty inline struts are described below.

Empty inline leaves (including comment-only leaves) contribute first-font line-height struts to occupied and forced horizontal lines. Nonzero horizontal padding, borders or margins make an empty leaf participate in line geometry; horizontal padding/borders also retain background, border and link fragments. Background-only and vertical-edge-only empty lines remain phantom. Multi-line parent struts and general decorated-inline fragmentation remain partial.

Trailing nonnegative inline padding and borders preserve admitted preferred tab phases when there is no leading edge and neither constraints nor saturation change the undecorated preferred width. Trailing edges remain on the last forced line. Minimum-content boundary summaries still stop at decorated mixed boxes; resized boxes and unsupported tab phases retain their prior approximation.

Nonnegative leading inline padding and borders translate admitted preferred tab origins and their own preferred contribution, including a known first forced line. This translation requires unchanged unsaturated width before edge-origin adjustment; old minimum contributions are bounded by the translated own maximum while word-boundary producers remain unchanged. Leading/trailing edges stay on first/last forced lines. Resized boxes and unsupported or incompatible phases remain partial.

Native-font Unicode in pre-wrap and break-spaces also uses placement-matched continuous native advances and UTF8 chunk resets for preferred tab sizing within the existing whole-node shaping ceiling. This maximum-content summary leaves the current Unicode soft-break opportunities and minimum-word producers unchanged. Native Unicode wrapping formfeed mixtures also retain these preferred phases with placement-matched formfeed advances. Unsupported or incompatible phases remain partial.

Fully visited empty inline subtrees retain each participating parent first-font line-height strut. Emptiness propagates only from the immediately completed exact inline child during the existing guarded walk; refused children cannot reuse an earlier result. Phantom lines remain absent without participating horizontal edges or a forced break. General multiline parent struts, hidden/atomic subtrees and advanced baseline alignment remain partial.

A known preferred tab phase survives a negative trailing inline margin with zero leading margin, unsaturated fragment metrics and a positive remaining last-line advance even after removing the first tab’s local advance on an unbroken line. Word-boundary minima retain their existing split. Negative leading origins, nonpositive trailing advances, saturated and incompatible phases remain partial.

Positive leading inline margins can retain a bounded negative trailing-margin tab phase when the own-origin first line is unsaturated and the conservative remaining advance stays positive. The existing own-origin maximum caps the fragment minimum for these admitted cases; forced last-line advances exclude the leading margin. Negative leading origins, backward advances, saturated metrics and incompatible phases remain partial.

Fully visited inline boxes whose text collapses without producing glyphs or forcing a break retain their first-font line-height strut. The existing text walk reports this outcome without an additional scan. Preserved whitespace, forced breaks, refused/suppressed children and general multiline parent struts remain outside this bounded proof; phantom lines remain absent without participating edges or a forced break.

Inline ancestors retain their first-font strut when newly emitted atoms remain on the same positive-height, unsaturated line. This uses existing line and atom identities without another traversal or marker for occupied content. Forced, wrapped, zero-height and saturated-line witnesses remain outside this bounded path; general multiline ancestor struts and baseline alignment remain partial.

The occupied single-line inline ancestor strut path also covers zero-minimum containing blocks when exact admitted ordinary-text outcomes prove the subtree has no forced break. The existing text walk carries this distinction without another scan or a counter; nonempty preserved-text, forced, hidden/refused, wrapped and saturated witnesses retain their bounded exclusions.

Completed preserved-text producers also report whether their existing walk forced a line break. Unforced preserved glyphs, spaces and tabs therefore retain single-line inline ancestor struts in zero-minimum containing blocks. The proof preserves CR/LF/CRLF, incomplete/refused traversal, soft-wrap, hidden and saturation exclusions without another scan or counter; general multiline ancestor struts and baseline alignment remain partial.

Childless atomic inline boxes also report their completed outer atom admission. Their inline ancestors retain first-font struts on the same unsaturated line in zero-minimum containing blocks, including empty inline-block and inline-flex boxes with edges or margins. Nonempty, suppressed, incomplete/refused, forced and wrapped witnesses retain their bounded exclusions; general multiline struts and baseline alignment remain partial. No additional traversal or counter is used.

Admitted inline image fragments retain enclosing first-font struts on the same unsaturated line in zero-minimum containing blocks. Existing image dimensions, edges, margins and link geometry remain part of the admitted fragment. Zero-size or refused images provide no completion witness, and block, hidden, forced and wrapped cases retain their bounded exclusions. Other replaced producers and general multiline struts/baseline alignment remain partial.

Admitted ordinary form-control fragments retain enclosing first-font struts on the same unsaturated line in zero-minimum containing blocks. Existing control dimensions, margins and hit targets remain attached to the fragment. Hidden, zero-size/refused, block, forced and wrapped witnesses retain their bounded exclusions. Loaded image controls, activation/submission behavior and general multiline struts/baseline alignment remain outside this increment.

Admitted loaded image-control fragments also retain enclosing first-font struts on the same unsaturated line in zero-minimum containing blocks, preserving content dimensions, edges, margins and hit targets. Zero-content/refused, hidden, block, forced and wrapped witnesses retain their bounded exclusions. Decoder/network and activation/submission behavior are unchanged; general multiline struts and baseline alignment remain partial.

Inline canvas and video boxes admitted by the existing local layout producer retain enclosing same-line first-font line-height struts even when the containing block minimum is zero. Existing content dimensions, edges, margins and link targets are preserved. Scripting-disabled canvas uses ordinary fallback layout; SVG, decoding and media lifecycle are unchanged. General multiline struts and baseline alignment remain partial.

Atomic inline boxes whose inner layout emits no atoms retain enclosing same-line first-font struts at zero containing-block minima, including comment-only or collapsed-empty contents. The existing completed outer atom and inner span marks establish this bounded witness without rescanning descendants. Dimensions, margins, edges and link targets are preserved; text-bearing atomic baselines, forced/wrapped contexts and general multiline struts remain partial.

Enclosing same-line first-font struts now distinguish an atomic inline box's inner line completion from its surrounding formatting flow. Occupied inline-block and inline-flex outer atoms retain ancestor struts at zero block minima without changing their global atom line numbers or native baseline selection. Genuine outer wrapping and forced breaks, including zero-height forced breaks, still end the bounded witness. Inner content completion and general multiline/baseline conformance remain partial.

Active inline ancestor first-font metrics now follow admitted local content across forced, preserved and wrapped descendant lines. Metrics join the current line after actual text, atomic, control or supported image-box admission, and on real forced lines, preserving phantom emptiness and a prefix line before the first child wraps. Flow restoration keeps the following context independent, including negative descent at zero line-height. Direct SVG producer admission is excluded from this retention hook; real forced lines still retain active ancestor metrics. General baseline and complete multiline conformance remain partial.

Inline-block scroll containers align using the bottom margin-edge baseline clamped to their border box, rather than a descendant text baseline. Computed hidden, auto and scroll overflow use the existing overflow-axis rules; visible and clip retain content-derived baselines. Local dimensions, nested text and link geometry remain attached to the box. Inline-flex baseline selection is separate; general baseline and writing-mode conformance remain partial.

Non-scroll inline-blocks without a content-derived baseline synthesize their alphabetic baseline at the bottom margin edge, including signed bottom margins, empty or collapsed contents and decorations. Content-derived baselines, scroll-container border clamping and inline-flex selection retain their separate rules. Dimensions and native-font/link geometry remain attached to the box; general baseline and writing-mode conformance remain partial.

Empty inline-flex containers synthesize their alphabetic baseline at the bottom margin edge, including signed margins and row/column directions. Scroll-container fallback baselines are clamped to the border box using computed overflow axes. Existing occupied flex-item baseline selection, dimensions and native-font/link geometry are preserved; general flex baseline and writing-mode conformance remain partial.

For the supported non-baseline flex alignment modes, an inline-flex container with an empty startmost item synthesizes that item's baseline from its bottom border edge instead of borrowing text from a later row item. Existing order and direction determine the startmost item; occupied first-item content selection and empty-container synthesis retain their separate paths. Shared flex baseline alignment, richer replaced-content baseline producers and general writing-mode conformance remain partial.

Existing inline HTML images inside a non-replaced startmost flex item can supply its first-line content baseline, including image-only first lines before later text or images. Direct replaced flex items, block-level images, SVG, canvas and video keep their separate baseline paths. Local image dimensions, native-font geometry and link hits remain attached to the item; general replaced-content and flex baseline conformance remain partial.

A direct forced empty first line in a non-replaced startmost flex item retains its first-font baseline through item positioning and decorations, including ordinary breaks and preserved newlines. Earlier nested-flow content keeps its baseline priority; collapsed or suppressed contents do not create an empty-line baseline. Nested-block baseline propagation and general flex alignment remain partial.

A last direct forced empty line in a non-scroll inline-block supplies its first-font baseline, including ordinary breaks and preserved newlines, rather than reusing preceding text or an empty-box margin baseline. Box-relative metrics preserve decorations and positioning; later occupied lines retain priority. Scroll-container and inline-flex baseline paths remain separate. Nested-block empty-baseline propagation and general alignment remain partial.

Ordinary non-scroll block descendants carry their last real forced-empty-line baseline through parent flow restoration to a containing non-scroll inline-block, including multiple levels and later empty or suppressed siblings. Later occupied lines retain priority, and box-relative metrics preserve decorations and positioning. First-baseline propagation and scroll, table, flex and grid contribution rules remain partial; their separate baseline paths are preserved.

Ordinary non-scroll block descendants carry their first real forced-empty-line baseline to a non-replaced startmost flex item, including nested blocks and preserved newlines. Real line-completion identity keeps an earlier nested empty line ahead of later direct empty lines, while earlier occupied content retains priority. Decorations and native-font/link geometry stay attached to the item. Scroll, table, flex and grid contribution integration and general baseline alignment remain partial.

Inline-flex scroll containers clamp their selected content or synthesized baseline to the border edges using computed overflow axes. In-range content baselines retain their position, while visible and clip containers preserve unclamped content baselines. Item positioning, decorations, native-font geometry and link hits remain attached to their boxes. General flex baseline alignment, other-container contributions and writing-mode conformance remain partial.

A scrollable non-replaced startmost flex item clamps its exported occupied or forced-empty first-line baseline to its own border edges. Computed overflow axes, item positioning and decorations determine that clamp before the enclosing inline-flex container selects its baseline. Visible and clip item contributions remain unclamped; general flex baseline alignment and writing-mode conformance remain partial.

Horizontal row and row-reverse flex items accept `baseline`, `first baseline` and `baseline first` alignment through the shared literal, variable and native declaration paths. Non-auto cross-margin participants share their first baseline, contribute signed above/below distances to each line, and export the shared baseline from inline-flex containers. Definite nowrap cross sizes retain their size. Column/orthogonal, last-baseline, nested formatting-context baseline production, grid baseline alignment and fragmentation remain partial.

Nested flex items contribute the first baseline selected by their own flex formatting context, including an inner shared baseline whose first participating item is later in source order. Enclosing row alignment and inline-flex export preserve nested border geometry and computed scroll clamping. Traversal retains the existing layout-depth safety budget. Other nested formatting contexts, orthogonal and last-baseline behavior, full relayout and fragmentation acceptance remain partial.

Anonymous flex items use the existing computed inherited-style producer for their text flow, including wrapped text alignment and line metrics, while noninherited box and flex properties retain initial values. Whitespace-only item suppression remains in place. Text-sequence coalescing across intervening nodes, display-contents integration, collapsed items and complete flex item-generation acceptance remain partial.

Horizontal flex rows admit wrap-reverse through shared literal, variable and shorthand parsing. Lines and flex-relative item edges reverse their cross progression while logical start/end remain physical writing-mode edges. First-baseline groups retain physical self-start within each reversed line; native text and link geometry move with the items. Column line wrapping, orthogonal writing modes, display-contents, collapsed items and complete flex item-generation/fragmentation acceptance remain partial.

Explicit safe and unsafe positional align-items/align-self values retain their overflow mode through computed CSS, variables, CSS-wide copies and native declaration admission. Flex cross-axis consumers apply safe overflow fallback at flex-start after sizing and auto-margin handling; unsafe retains the requested position. Supported horizontal self-start/end edges and the shared grid block-axis consumer preserve their existing geometry paths. Prefixed normal is admitted only for align-self and uses the existing normal sizing behavior. Fixed grid row sizing, broader replaced-item normal sizing, writing modes, default scroll safety, full baseline grammar and complete alignment acceptance remain partial.

Explicit safe and unsafe positional justify-content/align-content values retain their mode through shared CSS admission and computed copies. Flex main-axis and horizontal multiline cross-axis distribution resolve safe overflow at flex-start, including reversed axes, while unsafe preserves the requested position. Grid block-axis content distribution and supported explicit inline-column distribution use signed track space for explicit modes; existing bare/default overflow policy remains separate. Auto-margin priority, native text and link movement remain attached to actual items. Column wrapping, orthogonal modes, default scroll safety and complete content alignment remain partial.

Physical left/right justify-content values, including explicit safe/unsafe modes, use property-specific CSS grammar and reach flex main-axis and supported grid inline-column consumers. Horizontal flex reversal preserves the physical edge; column axes use logical start, while safe overflow first falls back to flex-start. Align-content/items/self reject these physical values. Existing bare grid overflow policy remains separate, with explicit modes using signed space. Auto margins, native geometry and links retain their actual-item paths. Orthogonal modes, default scroll safety and full alignment acceptance remain partial.

Both explicit first-baseline item-alignment spellings use the existing first-baseline computed state, contribution and export consumers. CSS-wide copies, token whitespace and native admission preserve that equivalence. Existing auto-margin exclusion, reversed-line first-baseline geometry and native link movement remain attached to the items. Last-baseline, content/grid/column/orthogonal baseline integration and full alignment acceptance remain partial.

`place-content` expands supported one- or two-component content alignment into `align-content` followed by `justify-content`, including multiword safe/unsafe modes and physical left/right only in the second component. An omitted justification copies the first component. Existing literal, variable, CSS-wide reset/inherit and native declaration admission paths preserve both longhands and grid stretching metadata. Unsupported baseline content values remain unparsed as required by the admitted alignment specification; content-baseline integration and full alignment acceptance remain partial.

Grid `justify-items` and `justify-self` retain distinct computed `left` and `right` states through the existing ordered literal, variable, CSS-wide and inline style paths. Supported horizontal left-to-right grid items align their margin boxes to physical grid-area edges; automatic and anonymous widths reuse the nonstretch intrinsic sizing path. Explicit and anonymous placement preserve constraints, decorations, signed free space and auto-margin precedence, with paint and hit records following item movement. Other writing modes, non-grid applicability and complete grid alignment remain partial.

Explicit `safe` and `unsafe` grid item inline positions retain their overflow modes through computed style and the existing cascade. In supported horizontal LTR geometry, safe overflow falls back to the start edge; unsafe honors signed alignment. Positive free space goes to auto margins first, while overflowing grid auto margins resolve to zero before alignment. Self-only prefixed normal retains normal sizing. Anonymous text uses the same signed offset policy. Default scroll safety, legacy, other writing modes, spanning and complete grid alignment remain partial.

Grid inline self-alignment retains distinct `self-start`, `self-end`, `flex-start`, and `flex-end` computed positions, including explicit safe/unsafe modes. Supported horizontal LTR grid subjects and containers resolve self positions to their corresponding edges; outside flex layout, flex positions resolve as start/end. Existing intrinsic and anonymous sizing, signed overflow offsets, auto margins and paint/hit movement consume the positions. RTL and orthogonal writing modes, non-grid integration, baseline/legacy and complete grid alignment remain partial.

`place-items` assigns the existing align-items and justify-items producers at one cascade position, including bounded multiword values and omission copying. CSS-wide inheritance/reset, paired inline stylesheet rollback, variables, invalid computed values and importance/order preserve both components. Malformed ordinary input changes neither component; refused substitution or an unavailable first producer declines complete computation. Unsupported grid baseline/legacy geometry and last-baseline alignment remain partial. Shorthand component readback/removal, other writing modes and complete flex/grid alignment remain partial.

`place-self` assigns the existing align-self and justify-self producers at one cascade position, including auto, multiword self positions and omission copying. Computed auto remains unresolved for layout to use item defaults. CSS-wide independent inheritance/reset, paired inline stylesheet rollback, variables and importance/order preserve both components. Malformed ordinary values change neither field; refused substitution or an unavailable first producer declines complete computation. Component readback/removal, unsupported baseline geometry, other writing modes and complete alignment remain partial.

Native inline declaration CSSOM exposes `justify-items` and `justify-self` through camel-case and dashed members and existing property methods, indexed names, `cssText` and removal. Shared specified grammar preserves variable spelling and CSS-wide values, rejects malformed ordinary values without mutation, and keeps valid unsupported geometry recognizable. Invalid priorities and real work/copy refusals preserve committed attributes. The existing grid consumers observe successful mutations. Full shorthand component readback/removal, computed-style exposure, complete declaration CSSOM and unsupported alignment geometry remain partial.

Native declaration priority readback is available for the existing supported inline longhand and margin/padding/inset/flex/gap shorthand subset, preserving custom-property case and specified important flags without mutation. Read-only computed declarations report empty priority. Complete background/border/font/overflow/text-decoration/white-space shorthand priority inventories and full declaration CSSOM remain partial; existing resource and receiver guards apply.

Live computed declarations expose `justify-items` and `justify-self` through camel-case and dashed attributes and property readback from the shared rendering cascade. Supported computed keywords preserve `auto`, explicit safe/unsafe policy and physical/self/flex distinctions without substituting used geometry. Unsupported baseline/legacy winners remain unavailable; computed own-property descriptor inspection, complete alignment geometry, writing modes and declaration CSSOM remain partial.

Existing supported computed properties expose their exact lowercase dashed attributes alongside camel-case attributes and property methods, sharing the live cascade, owner/read-only guards and funded serialization. This covers content visibility, pointer events, z-index, tab size, whitespace components, font size, touch action and overflow axes. Complete computed property inventories and descriptor inspection remain partial.

Native inline getPropertyPriority reads overflow and physical-axis importance through shared renderer keyword grammar and existing declaration winner flags. The shorthand is important only when both constituent priority queries are important; missing or mixed flags return an empty shorthand priority. Unresolved variables retain specified priority. Reads remain live and mutation-free. Inline overflow value readback, removal, direct axis value interfaces and full indexed shorthand serialization remain partial.

Native inline declaration methods use ASCII-insensitive CSS property names, keeping custom property names case sensitive and separate from camel-case style attributes. Names outside the current native property inventory return an empty method value or produce no mutation; argument conversion and genuine receiver, read-only and resource guards remain active. Complete CSS property coverage remains partial.

Computed declaration property-value methods return an empty string for names outside the current supported computed inventory, without translating camel-case attribute names. Genuine owner/receiver, argument conversion, read-only and funded name-work guards remain active. Supported CSS names and custom property case retain their live renderer readback; complete computed coverage remains partial.

Native inline and computed style declarations expose read-only `parentRule` as null, retaining declaration ownership and supported live style values. Inline enumeration includes the inherited member without adding an own declaration index or descriptor. Rule-backed CSSStyleDeclaration objects and complete computed enumeration remain partial.

Computed style `cssText` reads return an empty string. Assignment performs normal string conversion and then throws `NoModificationAllowedError`, preserving the declaration and live values; Symbol and abrupt conversion errors retain their earlier failure. Native ownership and work guards remain active. Inline serialization and complete computed enumeration retain their existing scope.

Inline style declaration methods ignore arguments beyond their declared parameters. Argument expressions still evaluate in order, and declared names, values and priority retain their ordinary conversions; ignored extra values are not converted. Native receiver, required-argument, priority and mutation/refusal guards remain active.

Inline setProperty rejects a nonempty priority other than an ASCII case-insensitive important as a silent no-op before value parsing, for supported normal and custom properties. Declared arguments still undergo normal conversion first. An empty value removes the declaration regardless of priority; valid writes retain resource and supported-grammar checks.

For supported ordinary inline CSS properties, nonempty values consisting only of CSS whitespace are invalid-value no-ops through setProperty and property assignment. The declaration, priority and mutation observations are preserved; exactly empty values still remove. This scan charges real work, and valid writes retain existing resource checks. Custom-property whitespace semantics remain partial.

All currently supported ordinary inline CSS property attributes use the existing native string conversion path for camel-cased and dashed names. Object conversion runs once with the normal string hint, null maps to an empty value and removes the declaration, and Symbol or abrupt conversions precede mutation. Unknown names retain the existing unsupported boundary; existing cssText and selected-property behavior remains.

getComputedStyle keeps the actual Element target when a converted nonempty pseudo argument does not start with a colon, including strings with leading whitespace. Normal argument conversion, Element/owner checks and live renderer reads remain active. Colon-prefixed pseudo-element handling and rendering remain incomplete and retain the existing unsupported boundary.

For supported ordinary inline CSS properties, nonempty values whose component list contains only comments and CSS whitespace preserve the existing declaration. The existing quote-aware comment scanner is funded with native work/copy charges before allocation; quoted comment markers remain values. Exact empty removal, custom-property handling and nonempty grammar/refusal boundaries remain unchanged.

Supported ordinary inline property values ending in an embedded `!important` suffix are invalid-value no-ops. The existing suffix scan is funded before use; the independent priority argument and authored declaration-block priority parsing keep their existing behavior. Custom values and other nonempty grammar remain bounded as before.

Supported inline custom-property specified values retain their authored comments when read or removed. Reassigning identical value and priority leaves the declaration and mutation queue unchanged. Ordinary property comment handling remains unchanged. Broader custom whitespace, declaration-block parsing and computed serialization remain partial.

Inline width, height and their min/max longhand setters reuse the existing declaration/layout sizing grammar. Values rejected by that grammar preserve the declaration. Native source work/copy accounting precedes temporary declaration construction and parsing; supported valid syntax, exact empty removal and other property handling retain their existing behavior. Broader sizing syntax and CSSOM remain partial.

Inline physical margin and padding longhand setters reuse the existing declaration/layout box-spacing grammar. Values rejected by that grammar preserve the declaration. Native source work/copy accounting precedes temporary declaration construction and parsing; supported valid syntax, exact empty removal and other property handling retain their existing behavior. Broader box-spacing syntax and CSSOM remain partial.

Inline physical inset longhand and shorthand setters reuse the existing declaration/layout inset grammar. Values rejected by that grammar preserve the declaration. Native source work/copy accounting precedes temporary declaration construction and parsing; supported valid syntax, exact empty removal and other property handling retain their existing behavior. Broader inset syntax and CSSOM remain partial.

Inline font family, style, weight, size and line-height setters reuse the existing declaration/layout font-longhand grammar. Values rejected by that grammar preserve the declaration. Native source work/copy accounting precedes temporary declaration construction and parsing; supported valid syntax, exact empty removal and other property handling retain their existing behavior. Broader font-longhand syntax and CSSOM remain partial.

Inline flex direction, wrap, grow, shrink and basis setters reuse the existing declaration/layout flex-longhand grammar. Values rejected by that grammar preserve the declaration. Native source work/copy accounting precedes temporary declaration construction and parsing; supported valid syntax, exact empty removal and other property handling retain their existing behavior. Broader flex-longhand syntax and CSSOM remain partial.

Inline display and box-sizing setters reuse the existing declaration/layout box-generation grammar. Values rejected by that grammar preserve the declaration. Native source work/copy accounting precedes temporary declaration construction and parsing; supported valid syntax, exact empty removal and other property handling retain their existing behavior. Broader box-generation syntax and CSSOM remain partial.

Inline align-items, align-self and justify-content setters reuse the existing declaration/layout alignment grammar. Values rejected by that grammar preserve the declaration. Native source work/copy accounting precedes temporary declaration construction and parsing; supported valid syntax, exact empty removal and other property handling retain their existing behavior. Broader alignment syntax and CSSOM remain partial.

Inline background-position, background-repeat and background-size setters reuse the existing declaration/layout background placement grammar. Values rejected by that grammar preserve the declaration. Native source work/copy accounting precedes temporary declaration construction and parsing; supported valid syntax, exact empty removal and other property handling retain their existing behavior. Two-keyword repeat/no-repeat values use the first keyword for the horizontal axis and the second for the vertical axis, including existing inline longhand setters. Round, space, multiple layers and broader CSSOM remain partial.

Authored background shorthand supports one bitmap URL or none, the existing opaque colors, transparent and currentColor, the supported repeat keywords or a pair of repeat/no-repeat axis keywords, physical position with optional size, and one or two border-box, padding-box or content-box values. One box sets both background-origin and background-clip; with two, the first sets origin and the second clip, including when separated by other components. Omitted represented background fields reset to their initial values. URL case and stylesheet ownership survive substitution. Unsupported compounds are rejected as a whole; multiple layers, gradients, attachment, broader repeat syntax and indexed inline shorthand expansion remain incomplete.

Inline gap, row-gap and column-gap setters reuse the existing gap length grammar with source work/copy accounting before temporary declaration parsing. Gap longhand admission now uses the same finite length grammar as layout, so none is rejected by setters and CSS text instead of replacing valid declarations. Supported literals, calculations, percentages, normal, variables and CSS-wide values retain their existing behavior. Broader spacing and CSSOM remain partial.

Inline margin, padding and flex setters reuse the existing declaration/layout margin, padding and flex shorthand grammar. Values rejected by that grammar preserve the declaration. Native source work/copy accounting precedes temporary declaration construction and parsing; supported valid syntax, exact empty removal and other property handling retain their existing behavior. Broader shorthand syntax and CSSOM remain partial.

Inline text-align setters reuse the existing declaration/layout alignment grammar. Values rejected by that grammar preserve the declaration. Native source work/copy accounting precedes temporary declaration construction and parsing; supported valid syntax, exact empty removal and other property handling retain their existing behavior. Broader alignment syntax and CSSOM remain partial.

Raw inline declaration reads, priorities, indexed names and removal results now discard invalid values from the existing represented finite grammar. Mutation and raw selection share the same source-funded parser; the declaration parser also shares its existing finite value checks with block parsing. Valid earlier declarations survive invalid later text, including invalid important declarations. Broader grammar, shorthand reconstruction and complete CSSOM remain partial.

Raw inline background-image value, priority, indexed-name and removal readback skips values outside the existing single-URL/keyword grammar. URL spelling and existing variable/CSS-wide representation remain intact. Typed image and whole CSS text mutation retain their explicit unsupported-input refusals; complete image grammar and CSSOM remain partial.

Native inline position setters and raw value selection reuse the existing position declaration grammar. Invalid literals preserve prior declarations and cannot mask an earlier valid raw value. Existing keyword, variable and CSS-wide representation, mutation observation and resource guards remain; this adds no positioning layout grammar or complete CSSOM claim.

Native transform specified-value reads and removal recognize declaration-name comments and CSS whitespace through the shared inline scanner. Existing duplicate priority, invalid-value handling and explicit unsupported transform refusals remain; no transform layout or computed grammar is added.

Raw style validation separates a genuine trailing declaration priority before applying the existing ordinary value guard. Supported raw priorities retain exact attribute spelling and existing CSSOM behavior; URL, escape, control-character, namespace and atomic mutation restrictions remain. This adds no property-value grammar or complete CSSOM claim.

Raw style mutations recognize supported declaration-name comment trivia through the existing native scanner, preserving exact attribute text. Ordinary value, priority, namespace, resource and atomic mutation restrictions remain; this adds no property-value grammar or complete CSSOM claim.

Raw style mutation recognizes ASCII case in supported CSS property names through the canonical property registry, while retaining existing host-member aliases and exact attribute text. Name bounds and native value, priority, namespace, resource and atomic mutation restrictions remain. This adds no property-value grammar or complete CSSOM claim.

Raw style attributes admit the existing finite native custom-property names and values, retaining case-sensitive identity, exact attribute text and declaration priority. Existing name/value bounds, value safety, namespace, resource and atomic mutation restrictions remain; this introduces no additional custom-value syntax or URL authority.

Raw style declaration values reuse native comment normalization before priority and value validation, including comments around a genuine trailing important marker. Exact attribute text and quoted comment-like text are retained. Existing raw string/custom-value bounds are checked before normalization allocation; control/escape, semantic value, namespace, resource and atomic mutation restrictions remain. This adds no new value syntax or resource authority.

Custom-property setProperty calls ignore values containing an embedded terminal important marker, including supported surrounding comment trivia, through the same metered invalid-value scan as ordinary properties. The separate priority argument, exact existing custom values and case-sensitive names, conversion order, observers, syntax restrictions and resource/atomic mutation guards remain in place. No additional custom-value grammar is introduced.

Inline CSSOM exposes the existing finite align-content grammar through property and method setters/readback, declaration priority, indexing, raw style attributes and cssText. Values reuse the existing alignment parser and mutation guards; malformed semantic values preserve the prior declaration. Existing conversion, observer, namespace, resource and atomic transfer restrictions remain. This does not add a layout algorithm or computed-style exposure.

Inline CSSOM exposes the existing finite object-fit grammar through property and method setters/readback, declaration priority, indexing, raw style attributes and cssText. Values reuse the existing image placement parser and mutation guards; malformed semantic values preserve the prior declaration. Existing conversion, observer, namespace, resource and atomic transfer restrictions remain. This does not add a layout algorithm or computed-style exposure.

Inline CSSOM exposes the existing finite image-rendering grammar through property and method setters/readback, declaration priority, indexing, raw style attributes and cssText. Values reuse the existing image placement parser and mutation guards; malformed semantic values preserve the prior declaration. Existing conversion, observer, namespace, resource and atomic transfer restrictions remain. This does not add a layout algorithm or computed-style exposure.

Inline CSSOM exposes the existing finite object-position grammar through property and method setters/readback, declaration priority, indexing, raw style attributes and cssText. Values reuse the existing image placement parser and mutation guards; malformed semantic values preserve the prior declaration. Existing conversion, observer, namespace, resource and atomic transfer restrictions remain. This does not add a layout algorithm or computed-style exposure.

Inline CSSOM exposes the existing finite place-content grammar through property and method setters/readback, priority, raw style attributes and cssText. Existing priority and index expansion represents align-content followed by justify-content, including supported multiword and paired values. Existing parser, conversion, observer, namespace, resource and atomic transfer guards remain; malformed semantic input preserves prior declarations. This does not add an alignment/layout algorithm, shorthand component value readback/removal, computed exposure or complete alignment acceptance.

Inline CSSOM exposes the existing finite place-items grammar through property and method setters/readback, priority, raw style attributes and cssText. Existing priority and index expansion represents align-items followed by justify-items, including supported multiword and paired values. Existing parser, conversion, observer, namespace, resource and atomic transfer guards remain; malformed semantic input preserves prior declarations. This does not add an alignment/layout algorithm, shorthand component value readback/removal, computed exposure, unavailable baseline producers or complete alignment acceptance.

Inline CSSOM exposes the existing finite place-self grammar through property and method setters/readback, priority, raw style attributes and cssText. Existing priority and index expansion represents align-self followed by justify-self, including auto and supported multiword and paired values. Existing parser, conversion, observer, namespace, resource and atomic transfer guards remain; malformed semantic input preserves prior declarations. This does not add an alignment/layout algorithm, shorthand component value readback/removal, computed exposure, unavailable baseline producers or complete alignment acceptance.

Inline CSSOM exposes the existing finite flex-flow grammar through property and method setters/readback, raw attributes, cssText and atomic transfer. Indexed declarations and priority readback expand flex-flow into flex-direction followed by flex-wrap; omitted components keep the existing row/nowrap defaults, and explicit longhand priorities participate in the same cascade metadata. Invalid semantic values are ignored without replacing earlier valid declarations. Existing conversion, observer and resource guards remain. This does not add parser or layout behavior, shorthand component value readback/removal, computed-style exposure, or complete flexbox/CSSOM acceptance.

Inline CSSOM exposes the existing background-clip box literals through property and method mutation/readback, priority, indexed declarations, raw attributes, cssText and atomic transfer. Shared finite validation accepts the existing literal grammar and ignores malformed values before they replace valid declarations. Recognized text and multiple box-layer values remain specified winners with unavailable clipping, preserving the existing behavior instead of resurrecting an older supported value. Ordinary single-bitmap box backgrounds and their backing color honor rectangular border-box, padding-box and content-box painting areas using the resolved border and padding. Image sizing, positioning and repeat phase use the selected positioning area independently of clipping; transparent areas retain their box hit geometry. Ordinary single-bitmap backgrounds, including an existing opaque backing color, also clip to supported equal absolute circular corners on borderless boxes or boxes with fully transparent borders and uniform painting insets. The outer radius is normalized at final size before deriving the inner curve; image positioning and tile phase remain independent. Color and sampled image material are combined before applying curved edge coverage once; missing or unavailable images and no-repeat gaps retain the backing color. Opaque or unequal image borders, elliptical or unequal corners, native-control clipping, root-canvas parity, text/multilayer clipping, computed-style exposure, full background shorthand inventory and complete CSSOM/background acceptance remain incomplete. Existing conversion, namespace, observer and resource guards remain.

Ordinary single-bitmap backgrounds support border-box, padding-box and content-box background-origin values independently of the painting clip. Resolved border/padding select the image positioning area used for size, position and tile phase; the default remains padding-box. Ordered cascade, variables, CSS-wide keywords, accepted shorthand resets and finite inline CSSOM mutation/readback share the native property path. Invalid literals preserve the previous declaration; recognized multiple-area lists retain unavailable state without resurrecting an earlier supported value. Multiple layers, fixed attachment, root-canvas parity, native-control presentation and complete background/CSSOM acceptance remain incomplete. Existing conversion, namespace, observer, allocation and resource guards remain.

Inline CSSOM exposes the existing physical overflow-x and overflow-y values through native members and methods, specified readback, priority, independent indexed names, raw attributes, cssText and atomic transfer. Shared finite admission uses the existing axis parser, including the overlay alias, and ignores malformed values before replacing valid declarations. Existing cross-axis computed normalization and shorthand/longhand priority relationships remain. This does not add clipping or scrolling algorithms, computed-style interfaces, shorthand component value readback/removal, the full overflow shorthand indexed inventory, or complete overflow/CSSOM acceptance. Existing conversion, observer, namespace and resource guards remain.

Inline CSSOM now represents the complete existing two-physical-axis overflow shorthand in indexed declaration names, priority and whole-block mutation. Native shorthand setters and shared raw/block metadata use the existing finite axis grammar, ignoring malformed values before replacing valid declarations. Existing literal parsing, authored cascade and cross-axis normalization remain. This adds no new clipping or scrolling algorithm, computed-style producer, shorthand constituent value readback/removal, complete overflow/CSSOM acceptance or whole-requirement qualification. Existing conversion, observer, namespace and resource guards remain.

Inline CSSOM exposes the existing one- and two-length border-spacing values through native members and methods, specified readback, priority, indexed declarations, raw attributes, cssText and atomic transfer. Authored application and finite admission share the unchanged existing nonnegative length grammar, rejecting percentages and malformed declarations before replacing valid values. Existing conversion, observer, namespace and resource guards remain. This adds no table layout, inheritance/defaulting or computed-style producer, full table/CSSOM acceptance or whole-requirement qualification.

Inline CSSOM exposes the existing finite list-style-type literals through native members and methods, specified readback, priority, indexed declarations, raw attributes, cssText and atomic transfer. Authored application and finite admission share the existing none/decimal/disc/circle/square mapping. Disc, circle and square retain distinct computed values and emit their filled-circle, hollow-circle and filled-square symbols through native text rendering. The original bitmap fallback includes these three forms; existing font selection, inherited text color and marker ownership remain in place. The represented type channel handles initial, inherit and unset, including substituted values. Malformed native declarations cannot replace valid values. Existing conversion, observer, namespace and resource guards remain. Complete inside/outside marker placement, pseudo styling, counter systems and generated alternatives remain partial. This does not complete list images/position, computed-style exposure, full list-style shorthand metadata, list/CSSOM acceptance or whole-requirement qualification. Existing block marker generation follows computed `display:list-item`, including authored non-`li` elements; ordinary `display:block` list elements do not generate markers or consume an ordinal. HTML `li` value overrides remain restricted to `li` elements, and marker suppression with `list-style-type:none` retains item numbering.

Native inline CSSOM exposes the four physical border-width longhands and the complete border-width declaration inventory, using the existing one-to-four width parser and unchanged typed layout. Width priority readback accounts for valid full-border and physical-side resets without exposing their incomplete inventories. Literal admission rejects invalid widths before mutation; existing CSS-wide/variable, conversion, resource, observer and transfer guards remain. This does not add length syntax, layout or computed-style producers, constituent specified-value serialization/removal from shorthand declarations, complete border/color/style inventories, or whole-requirement acceptance.

Native inline CSSOM also exposes the physical border-style/color members and complete four-side inventories for their shorthands. Authored application and finite admission share the existing solid/none/hidden mapping and existing named/hex/rgb/rgba/currentcolor/transparent color grammar, including retained alpha. Priority-only reset projection is bounded to the requested channel; the complete full-border metadata inventory is described below. Existing conversion, observer, transfer and resource refusals apply. This adds no line-style rendering, color syntax, layout or computed producer, constituent specified-value serialization/removal, or whole-requirement acceptance.

Native inline CSSOM exposes the four physical border shorthands using the existing finite border parser and expands each into its width/style/color indexed metadata. Priority queries account for intersecting side/channel shorthands and authored full-border resets. Existing conversion, observer, transfer and resource guards apply. This adds no border syntax or rendering, constituent specified-value synthesis/removal, or whole-requirement acceptance.

Ordinary block boxes and decoded HTML images with uniform solid circular borders also paint a transparent ring when no color background is present, preserving underlying content and border alpha. This admission uses the existing equal absolute circular radius subset with no background image or non-border-box color clip; arbitrary unequal or elliptical borders remain incomplete. Transparent circular rings omit fully covered central interior spans without touching their destination pixels; curved border boundaries retain the existing coverage and alpha calculation. Existing opaque color backgrounds with uniform solid circular borders fill fully covered interior spans directly. Curved boundaries retain the existing single-composite coverage and alpha calculation, with the same clipping and box geometry. This adds no radius syntax, unequal or elliptical corners, native-control admission or whole-requirement acceptance.

Native inline CSSOM exposes border-radius and its four corner members through the existing authored radius grammar and four-corner indexed metadata. Priority queries keep unrelated border resets separate from radii and border-spacing. The existing cascade retains unavailable state for elliptical, percentage or unsupported winning radii, including calculations with zero or canceled percentage terms; it never resolves an unavailable percentage reference as zero to invent a circular clip. Supported absolute and font-relative calculations retain their existing behavior, with negative calculated results clamped to zero after font resolution. Absolute, font-relative and calculated horizontal and vertical radius axes are compared after font resolution and nonnegative computation, so equivalent computed circles retain supported image and color clipping. Genuinely unequal axes remain unavailable; coordinate-bound saturation cannot establish new circular equivalence. Painting remains limited to its existing equal absolute circular subset. This adds no radius geometry/paint syntax, constituent specified-value synthesis/removal or whole-requirement acceptance.

Native DOM attribute operations preserve unnamespaced HTML onfocusin/onfocusout content as passive DOMString data, including Attr aliases, mutation records and permitted copies. These names do not gain handler properties or script execution. Existing active-handler, foreign-namespace and materialization restrictions remain. Legacy-library workflow progress is bounded by its actual next initialization or interaction failure.

NamedNodeMap named reads reflect the live first matching qualified Attr, with HTML supported-name case filtering and existing native prototype precedence. Named descriptors are readonly and nonenumerable; own and inherited ordinary shadows retain their existing receiver behavior. Presence checks do not allocate Attr handles. Complete map key enumeration remains explicitly unsupported.

Native inline CSSOM admits existing finite full-border values and exposes all seventeen indexed reset components, including five reset-only border-image names. Full-border priority aggregates all components; reset-only priority reads do not expose image setters or rendering. Authored border-image priority combinations remain explicitly unavailable. Invalid finite values preserve native state, and existing resource, conversion, observer and transfer guards apply. Constituent specified-value reconstruction/removal and complete CSSOM acceptance remain partial.

The first bare OPTION appended or inserted before null into a fresh, empty, detached HTML SELECT registers real native selection state before the atomic DOM commit. Its native selectedness, value, identity and form owner survive supported whole-control connection and removal. This bounded edge preserves existing resource, range and observer guards. Subsequent interior edits, attributed nodes, foreign/inert documents and broader select construction remain guarded; complete DOM and selection-model acceptance remain partial.

Native HTML attribute operations retain classname as passive content data, distinct from class and the className property. Exact Attr aliases, raw UTF-16 values and permitted clone/import paths use the existing native storage and observer rules without changing class tokens or granting handler/resource authority. Broader unknown attributes and protected transfers retain their existing restrictions; complete attribute-family acceptance remains partial.

### Native text INPUT to checkable state

Owned native HTML text inputs can change to checkbox or radio, including connected/parser-authored and detached/parented controls. Form owner and tree root are preserved. A checked named radio transition stages unchecking only existing radio peers with the same nonempty name, form owner and tree root. A nonempty live text value becomes the value content attribute, with stable existing Attr identity and ordered type/value mutation records. Empty live values preserve the existing content default or default/on absence. Native identity, checkedness and dirty flags are retained; subsequent value writes use default/on mode. DOM and native changes share resource preflight. Native checkbox and radio controls can return to supported text states, including missing/invalid type defaults. The new editor reads the value content attribute (empty when absent), clears the dirty value flag, sanitizes for the target text state and initializes the newly applicable cursor at the beginning. Checkedness, dirty checkedness, form/root ownership and unrelated radio peers are retained. Native checkboxes and radios can also switch between each other without rewriting the value content attribute or editor, changing dirty flags or checkedness, or emitting a value mutation. A checked named control becoming radio stages unchecking only the same-owner, same-root radio peers; leaving radio does not reselect a peer. Native hidden inputs can enter the same supported text states: the value content default (empty when absent) initializes the sanitized editor, the dirty value flag clears, and newly applicable selection starts at the beginning. Existing owner/root, checked flags and Attr identity are retained; hidden-to-text type conversion occurs once through the shared transaction. Native hidden controls can also become checkbox or radio controls through the prepared default/on path. Raw content values are retained (empty attributes stay empty; missing attributes produce the default/on value), with no value-attribute rewrite or value mutation. Existing checked and dirty flags, owner/root and Attr identity are preserved; checked named radios stage only exact-owner/root/name peers before commit. Owned native checkboxes and radios can enter hidden state through the same prepared type transaction. The hidden value is the raw content default (empty when absent), with no value-attribute rewrite; checkedness, both dirty flags, owner/root and Attr identity are retained. Hidden controls remain noneditable and nonrendered but participate in ordinary native submission. Inert/foreign and other control-state transitions retain their existing boundaries; unpaired raw defaults require a native editor backend and are refused atomically.

Native form-less submit and image controls dispatch their ordinary click listeners, then perform no submission action or native error when no form owner exists. Disabledness and click cancellation still suppress defaults; associated controls keep their existing submission path. This applies to the App and native page input routes. It does not add command/popover behavior or change form submission APIs.


Native INPUT selection endpoint reads are partial: `selectionStart` and
`selectionEnd` expose the existing owned editor extent in UTF-16 code units,
including backward extents and non-BMP text. Email and other inapplicable input
states return null. Canonical saved getters retain native receiver and origin
checks. Endpoint writes remain explicitly unsupported; direction, range
replacement, unadmitted/inert editor backends, document Selection APIs and full
selection acceptance are separate work. These reads do not fabricate a
Window Selection or change editor, focus, value/default, or dirty state.

Bare main-document HTML textarea factories now stage an empty native editor with
the DOM node. Value/defaultValue reads and writes can therefore initialize a
still-parentless textarea before attachment. Namespace identity, existing
form capacity/payload bounds, retained storage, work and deadline checks remain
in effect; failed admission publishes neither node nor editor. Inert and foreign
elements do not receive a main-document native editor. This does not complete
textarea selection, range, raw-value or platform editing acceptance.

Native admitted HTMLTextAreaElement selectionStart/selectionEnd getters expose the existing editor extent in UTF-16 code units, including detached controls and normalized newlines. Canonical descriptors retain genuine receiver and origin checks, author shadows, nonmutating work/deadline refusal and explicit unsupported endpoint writes. Inert textareas still have no native editor. Direction, endpoint writes, setSelectionRange, setRangeText and Window Selection remain outside this increment.

Detached created main-document single SELECT elements can append created HTML OPTION children with value/label/selected/disabled attributes and at most one leaf Text. Native options, selectedness, dirty flags, caption and value are staged with the DOM edge; failed resource admission publishes neither. Existing DOM child collections observe committed edges. Later paragraphs describe bounded native interior edits and original optgroup admission; broader replacement, multiple/size modes and picker acceptance retain their separate boundaries.

Admitted main-document native single SELECT elements expose a stable live HTMLOptionsCollection view of their real option records, including native optgroups and whole-control connection. The view inherits HTMLCollection indexed/item/named lookup and tracks detached option construction. Canonical option selected getters/setters use the native selected index, per-option dirtiness and current default/reset rules; selection changes stage the native caption and editor before commit and do not rewrite selected attributes or fabricate input/change events. Empty created single selects can acquire the view before their first option. Standalone/inert/child-document option selectedness, unsupported select models, collection editing methods, collection selectedIndex/length writes and native picker acceptance remain incomplete and are not supplied by this increment.

Main-document genuine HTML form elements can retain ordinary author properties in the existing realm-owned VM descriptor store. Supported live named controls retain read priority over those properties and author prototypes; a later rename can expose the author property again. Native members and canonical numeric keys retain existing host routing. Named lookup is charged before author backing allocation, and origin, deadline and VM storage restrictions remain active. Form objects remain extensible while their native names change. Duplicate-name RadioNodeList, complete indexed/named enumeration, past-names state and descriptor replacement of a currently supported native name remain incomplete; this increment does not fabricate those models or establish complete form or framework compatibility.

Native main-document HTML form hosts can move through the checked child-list transaction, including append/insert, removal and replacement. Existing native descendant-control ownership is staged with the tree, retaining values, checkedness, author identity and supported reset/submission paths. IDs used by explicit form associations remain guarded before publication; foreign forms, unsupported structural/control/resource subtrees, depth, storage, work and cancellation restrictions remain active. This does not complete dynamic form reassociation, all control models or form/framework compatibility.

Native main-document form subtrees can be cloned through the detached DOM transaction with admitted text, textarea, radio and checkbox controls. Cloned controls retain live values and dirty checkedness separately from copied defaults, associate with their cloned form before connection, and reset independently. Shallow form copies have no descendants. Foreign and unsupported control/resource models, event-handler attributes, explicit checkbox form associations and explicit-association descendants of cloned forms, inert ancestry and existing allocation/work limits remain guarded before publication. Import/adoption and complete form/framework acceptance remain separate.

Admitted genuine main-document HTML INPUT elements expose the canonical boolean `indeterminate` property independently of checkedness, checked defaults and content attributes. Fresh detached inputs initially read false without admitting native control state; setting the flag uses the existing guarded input admission. Supported type transitions and form reset retain the flag, while cloned inputs start with a fresh false flag. Native checkbox activation toggles checkedness and clears indeterminateness before click listeners; cancellation restores both flags without undoing unrelated author changes. This state support does not provide a mixed-state glyph, CSS `:indeterminate`, switch rendering, or complete checkbox, inert-document, import/adoption or framework acceptance.

Native INPUT and TEXTAREA `select()` methods select the entire admitted text editor without changing focus, value/default or dirty-value state. Inapplicable INPUT modes and empty controls are no-ops. Changed extents queue trusted, bubbling, noncancelable `select` events after the current job, including detached owned editors. Native subsequent editing replaces the selected text. Canonical saved methods retain interface, origin and backend guards; task allocation failure leaves selection unchanged, and document stop/retirement clears pending tasks. Broader text-selection acceptance remains incomplete.

Native INPUT and TEXTAREA `setSelectionRange(start, end, direction)` methods admit UTF-16 offsets at native scalar boundaries, clamp to the current value and collapse reversed ranges at the end offset. Forward/backward caret placement for nonempty ranges, ordered numeric/string conversion, trusted queued `select` events and subsequent native substring replacement share the existing editor transaction. Inapplicable INPUT states throw `InvalidStateError`; inert/child native backends, offsets inside a surrogate pair and collapsed backward directions remain unsupported. Unsupported selections and resource refusal leave editor selection unchanged. Raw UTF-16 editor storage and broader selection acceptance remain incomplete.

Native INPUT and TEXTAREA `selectionStart`/`selectionEnd` setters now update the admitted editor using converted unsigned-long UTF-16 offsets. Start writes expand the end when needed; end writes collapse reversed extents. Existing saved canonical setters preserve genuine interface/origin checks and author overrides. Changed selections queue trusted `select` tasks through the same atomic range transaction, so later native typing replaces only the selected substring. Nonempty backward direction is retained; surrogate-interior offsets, collapsed backward direction and inert/child backends still fail before mutation. Value/default, dirty state and focus are unchanged by endpoint writes.

Native INPUT/TEXTAREA `selectionDirection` accessors expose the active caret end using Windows forward/backward conventions. Direction writes preserve selected extents and share the admitted range/select-task transaction. `none`, missing and invalid direction strings normalize to forward on Windows. Saved canonical accessors retain interface/origin and author-override behavior. Inapplicable INPUT getters return null and setters throw `InvalidStateError`; inert/child backends and collapsed backward direction remain unsupported before mutation.

Native INPUT/TEXTAREA `setRangeText` methods replace an admitted scalar-boundary UTF-16 range using one-argument current-selection or explicit-range overloads. Select/start/end/preserve modes update the native caret/extent, reset direction to the Windows default, and queue trusted select tasks only for changed selection. Script replacement dirties the value without input/change events or changing defaults/focus. Wrong brands, origin, enum/conversion errors and native resource refusal retain existing guards; unpaired surrogates, surrogate-interior boundaries and unadmitted backends remain unsupported.

Native main-document single SELECT controls with direct OPTION, Text and Comment children admit new detached OPTION insertion (append or before an existing direct option, Text or Comment node) and direct OPTION removal or relocation of an existing direct OPTION within the same native SELECT through the checked DOM/native transaction. Relocation preserves an explicitly empty selection and selected-node identity while updating indices and the existing DOM observer/range hooks. Surviving selectedness and dirtiness follow native node identity; fallback and captions, live options, form ownership and inherited disabledness stay synchronized. Fresh detached OPTION elements can acquire one original Text child through append/insert. Direct leaf Text and Comment children retain their DOM identities and positions while native option counts and selection indices skip them; changing those non-option children remains outside this transaction. Programmatic list updates do not fabricate input/change events. One-level original optgroup construction is described below; other interleaved node kinds, multiple/size models, replacement, standalone removed-option state and broader picker/model acceptance remain separate.

Native pointer activation of an associated HTML label dispatches the physical source click before forwarding to its current control. Canceling the source click suppresses control activation and focus. Uncanceled forwarding preserves native checkbox/radio preactivation, cancellation rollback, input/change events, and zero-sized submitter focus behavior. A matching current-page press/release and an unchanged connected label association are required; author changes do not retarget the original gesture. Keyboard and scripted label activation retain their separate boundaries.

Admitted native main-document single SELECT elements expose a read-only `selectedOptions` property with one stable live HTMLCollection per element. Its items, numeric lookup and namedItem follow the current native selected option across value/index writes, option selectedness changes and reset; the separate options collection remains an HTMLOptionsCollection. Canonical saved getters preserve native interface, origin/backend and resource checks. This bounded view does not admit multiple/size controls, child or inert backends, or broader option moves and picker behavior.

Existing sole leaf Text children of direct OPTION elements, or OPTION elements within one HTML OPTGROUP, in an admitted native main-document single SELECT support CharacterData setters and splices. The text node retains identity; normalized fallback value, display label and selected caption update atomically through the existing option content plan. Explicit value/label, dirty/default selectedness, empty selection, live collections and reset remain independent. Existing mutation observers and UTF-16 range hooks apply without input/change events. Multiple/size models, nested groups, complex option contents and protected outer control/resource ancestors remain guarded.

Original detached HTML OPTGROUP elements can acquire original detached OPTION children with at most one leaf Text. An original group, including an empty loading category, can then enter a supported single SELECT through append/insertBefore; its native rows, labels, disabledness and option identities are staged before the DOM edge commits. Existing choices retain their native selection/default/dirty state, and existing live collections observe committed group insertion and whole-select connection. Direct option edits can coexist with one-level groups. Existing one-level groups in the same supported native SELECT also admit original detached OPTION insertion, direct OPTION removal and same-group relocation. Native group rows and disabledness, selected-node identity, dirty/default state, caption and stable live options/selectedOptions are staged before the physical DOM edge; observer/range and connection hooks apply without synthetic events. Direct groups also support same-SELECT relocation and removal, preserving selected-node identity on moves and normalizing selection after removal. Empty categories retain native group rows and can subsequently receive options. Existing OPTION elements can also be reclassified between the direct choice list and direct groups, or between groups, within the same native single SELECT. Both parent lists and native rows are staged together; node/default/dirty identity and explicitly empty selection survive, while order, disabled ancestry, caption and stable live views update without input/change events. Whole existing one-level HTML OPTGROUP subtrees can transfer between two admitted native single SELECT controls through append/insertBefore. Both native owners are staged before the physical edge, preserving each option identity, live/default/dirty selectedness, group rows, current-owner reset, live collections and the existing observer/range hooks without synthetic input/change events. The destination option count and joint native payload are checked atomically, including empty groups. New detached group admission across owners, nested/foreign/resource content, multiple/size modes and broader picker/model acceptance remain separate.

Existing HTML OPTION elements can transfer between two admitted native single SELECT controls through appendChild or insertBefore, using their direct choice lists or one-level groups. Both native owners and the physical DOM edge are staged before one commit. Incoming selectedness, defaultSelected and dirtiness follow option identity; source fallback and destination selection normalize together, including an empty source or destination. Caption, value, disabled ancestry, current form association and stable live options/selectedOptions remain native. Existing connection, observer and range hooks apply without synthetic input/change events. Final joint option and payload limits are checked without counting the transferred option twice. Cross-parent group transfers, unsupported select models, complex/foreign/inert contents, replacement and broader picker/model acceptance retain their guards.

An original empty detached HTML single SELECT can also receive its first existing native OPTION from an admitted single SELECT. Both source fallback and new native control state are prepared before the edge commits; incoming live selection, default and dirty state follow option identity. Stable live collections and later whole-control connection, current form ownership, reset and submission use the native state. New-control capacity and joint option, payload and script resource limits remain enforced atomically. External form attributes on the new control, multiple/listbox modes and complex, foreign or inert contents remain guarded.

Decoded ordinary HTML images apply admitted minimum and maximum dimensions to their content rectangles, including border-box edges, intrinsic-ratio scaling when both dimensions are automatic, and minimum precedence when bounds conflict. Definite axes retain independent constraints. Original local application checks cover decoded image pixels, linked geometry, resize, scrolling and class changes. General flex/grid sizing and complete replaced-element acceptance remain partial.

Decoded HTML image buttons share intrinsic-ratio minimum/maximum size resolution with ordinary images, including opposing bounds, minimum precedence, definite dimensions, HTML size hints and content/border-box conversion. Native image content, outer control geometry and pointer-coordinate origins consume the same used dimensions. Missing-image caption fallback, canvas/video sizing, general flex/grid interactions and broader replaced-element acceptance remain separate coverage boundaries.

Decoded HTML images and image buttons in normal flow resolve percentage height and minimum/maximum height against an existing definite containing content height, including nested definite blocks and content/border-box bounds. Auto-height intervening blocks and intrinsic width measurements retain an unresolved percentage basis. Original local application checks cover painted geometry, resize, scrolling, class mutation and image-action clicks. Root, flex/grid and general positioned percentage-height acceptance remain partial.

The normal-flow HTML document element resolves percentage height and height bounds against the existing initial viewport height. Its definite content height then feeds normal-flow body, section and replaced-image percentage chains. Auto-height roots and intervening auto-height blocks retain an unresolved basis for percentage descendants; a root minimum alone does not create a definite child basis. Local application checks cover viewport-height resize, image pixels and edges, image-action coordinates, scrolling and root class changes. General root display behavior, XML roots, flex/grid and complete percentage-layout acceptance remain partial.

Normal-flow canvas boxes resolve percentage height and vertical minimum/maximum constraints against an existing definite containing content height. Intrinsic measurements and auto-height containers keep an unresolved basis. CSS sizing preserves the canvas natural dimensions and rendering context; local application checks cover painted edges, container resize, scrolling and interaction. General flex/grid, positioned sizing and complete replaced-element acceptance remain partial.

Canvas automatic dimensions apply intrinsic-ratio minimum/maximum constraints together, including minimum precedence and opposing bounds. A constrained definite axis supplies the automatic other axis; bounds on the automatic axis retain the definite dimension. Ratios use existing raw natural dimensions before final coordinate limits, and box-size conversion occurs once. Local application checks cover two-color bitmap geometry, resize, scrolling, class changes and actual canvas-link clicks without changing backing dimensions. Full flex/grid, positioned and replaced-element acceptance remain partial.

Absolutely and fixed-positioned canvas boxes resolve percentage height and vertical minimum/maximum constraints against the existing positioned containing height before deriving an automatic width. Absolute containing padding and resolved auto-height ancestors use the existing positioning geometry; fixed positioning uses its existing viewport or transformed containing block. CSS sizing preserves backing dimensions. Local checks cover two-color painting, resize, scroll, class changes and guarded link activation; full positioned, transformed, flex/grid and replaced-element acceptance remains partial.

Absolutely and fixed-positioned decoded HTML images and loaded image buttons apply the existing ratio and minimum/maximum sizing solver before automatic dimensions become definite placement styles. Percentage vertical bounds use the resolved positioned containing height; fixed axes, HTML size hints and existing content/border-box conversion remain bounded by the same layout rules. Local checks cover two-color image painting, viewport resize, scrolling, class changes, image-link activation and image-action coordinates without changing decoded resource pixels. Missing/zero-sized resources, other replaced producers and full positioned, transformed, flex/grid and replaced-element acceptance remain partial.

Positioned decoded HTML images apply the existing border-box padding and border subtraction to HTML width/height hints before used content dimensions are fixed. One-axis hints preserve the existing ratio derivation, explicit CSS dimensions keep precedence, and content dimensions floor at zero. Positioned decoded images and image buttons retain a nonempty padding/border box when content floors to zero. Local application checks cover painted content and borders, exclusive edges, resize, scrolling, class changes, image-link activation and image-action coordinates/clicks with unchanged decoded pixels; native controls cover image-button parity, absolute/fixed positioning, box sizing and zoom. Full positioned, transformed, flex/grid and replaced-element acceptance remains partial.

Decoded HTML images and image buttons also retain nonempty padding and border boxes in normal flow when one or both content dimensions reach zero. Their outer boxes continue to participate in flow spacing, border painting and image-action hit geometry; decoded content remains empty and resource pixels remain unchanged. Local checks cover block and inline placement, relative positioning, size hints and constraints, zoom, resizing, scrolling and class changes. Fully empty outer boxes and other resource/producer fallback paths retain their existing boundaries; broader flex/grid and replaced-element acceptance remains partial.

Positioned layout requests intrinsic width measurements only when the used width requires shrink-to-fit. Definite widths and non-replaced boxes stretched between opposing horizontal insets retain their existing dimensions without an unused subtree measurement. Automatic shrink-to-fit, bounds, containing-block geometry, painting, scrolling and hit testing retain their existing consumers; broader positioned and formatting-context conformance remains partial.

Inline-block layout requests intrinsic width measurements only for automatic shrink-to-fit. Definite widths retain their existing containing-block resolution, bounds, edges and line placement without an unused subtree measurement. Local checks preserve original text, geometry and painting through resizing, scrolling, class changes and link/control activation; broader inline, flex/grid and formatting-context acceptance remains partial.

Normal-flow separate-border tables keep their border geometry and overflow clip wide enough for the column minima already admitted by cell layout, including cell edges and horizontal border spacing. Narrow declared widths no longer clip those admitted columns solely because the outer table stayed narrower. Empty tables retain their previous behavior and finite layout bounds remain in force. Span resolution, collapsed borders, captions and broader table formatting acceptance remain partial.

### Table internal color layers

For the admitted separate-border, non-spanning table subset, row-group and
row background colors paint behind their originating cells. Cell backgrounds
remain above both layers. Horizontal and vertical border spacing, missing
cell slots retain the table background. Group colors do not extend to rows
outside that group. Hidden and empty groups contribute no color fragments. Existing cell geometry, content
sequence, clipping and input ownership remain unchanged. Background images,
spanning/collapsed table formatting and full table integration remain partial.

### Table header and footer placement

Within the admitted table subset, the first computed table-header-group is
placed before other row groups and the first table-footer-group after them.
Rows within each group keep their order, and additional header/footer groups
remain in the body sequence. Empty first groups consume their roles; hidden
groups and overridden display roles do not. Native document node identities
remain unchanged. Local checks cover HTML and CSS roles, nested tables,
anonymous rows, zoom, pixels, images, resize, scrolling and link/control input.
Captions, spans, collapsed borders, repeated printing and full table formatting
acceptance remain partial.

### Default top table captions

HTML captions and computed table-caption boxes retain their text, images and
links above the admitted table grid, including captions occurring after rows.
Caption sizing uses the grid border-edge width as its containing width; the
grid background, border and overflow clip remain below the captions. Multiple captions keep source order;
hidden captions are omitted, caption-only tables do not duplicate content,
and nested tables retain their own captions. Grid scrolling leaves captions
outside that scrollport. Native node identities remain unchanged. Local checks
cover pixels, resource retention, resize, scrolling, class changes and input.
Caption-side bottom, full intrinsic caption/wrapper sizing, spans, collapsed
borders, fragmentation and full table formatting acceptance remain partial.


Normal-flow separate-border table captions accept inherited `caption-side: top`
and `bottom`, initially top, including supported cascade resets, custom-property
substitution and inline CSSOM set/read/remove. Captions retain source order
within each side and occupy independent block boxes before or after the grid.
Bottom captions extend surrounding flow without enlarging grid decorations or
its own scroll area. Shared rows include the admitted natural content height of
non-spanning cells, so a nested table wrapper is not truncated to a smaller
declared cell height. Existing authored offline App coverage checks caption text,
images, pixels, links, resize, scrolling and dynamic style changes. Intrinsic
wrapper sizing, spans, collapsed borders, fragmentation and full table formatting
acceptance remain partial; this coverage does not establish live-site acceptance.


Normal-flow separate-border table sizing includes the largest admitted caption
min-content contribution in both its used minimum width and intrinsic table
width. Caption padding, borders and horizontal margins contribute once; grid
edges remain separate. A smaller declared cell width retains its measured
content minimum, allowing a nested caption-sized table to contribute to the
containing columns. Narrow declared or maximum table widths no longer make
an admitted unbreakable caption overflow solely because captions were omitted
from table sizing. Captions with display:none or out-of-flow positioning do not contribute;
invisible normal-flow captions retain their layout contribution. Full automatic/fixed
table widths, percentages, spans, baselines, collapsed borders and fragmentation
remain partial. Authored offline fixture coverage does not establish live-site
acceptance or a general performance improvement.


For admitted non-spanning separate-border automatic tables, remaining column
width after preferred demands is distributed to the first eligible class:
automatic columns with positive content width, empty automatic columns,
specified columns with positive content width, percentage columns, then the
remaining originating columns. Positive content and percentage classes grow
proportionally; zero-content classes share equally. A column retains specified
width provenance across its originating cells. Cumulative pixel rounding keeps
the admitted total width exact. Fixed layout, column boxes, spans and full
percentage sizing remain partial. Offline App coverage
does not establish live-site acceptance or general performance improvement.


For admitted finite-width cells in non-spanning separate-border automatic
tables, the preferred column contribution uses the specified content width
with the actual unbreakable content minimum as a floor. Wrappable text can
wrap within that contribution; natural cell height still determines the row
minimum. Inherited text styles do not create definite-width element boxes or
promote a text fragment's unwrapped width to its minimum. Physical padding and borders are added once, including border-box
sizing. Automatic and percentage cell contributions retain their existing
paths. Complete minimum/maximum constraint interactions, column boxes, spans,
fixed layout and percentage sizing remain partial. Offline App coverage does
not establish live-site acceptance or general performance improvement.

For admitted cells in non-spanning separate-border automatic tables, a
max-width below the unbreakable content minimum no longer reduces that
minimum. Preferred contributions still observe max-width before the minimum
floor is applied, and physical padding and borders are added once. This
keeps words within their assigned cell while retaining wrapped content height
and neighboring automatic content. Finite specified-width floors and min-width
precedence retain their existing behavior. Ordinary block constraints are
unchanged. Full cell constraint interactions and table sizing remain partial;
offline App coverage does not establish live-site acceptance or a general
performance improvement.

For admitted non-spanning separate-border automatic tables, column growth now
passes through minimum, percentage, specified and maximum sizing guesses.
Percentage columns reach their admitted percentage target before specified
non-percentage columns grow to preferred width; automatic preferred content
follows. Available space between adjacent guesses uses a common interpolation
weight with cumulative pixel rounding to preserve the exact assigned sum.
Existing cell minimum floors, physical edges, spacing and final excess-column
priorities remain. This bounded distribution uses the existing originating-cell
measures; complete percentage provenance, column boxes, spans, fixed layout,
collapsed borders, baselines and fragmentation remain partial. Offline App
checks do not establish live-site acceptance or a general performance gain.

Translation-only transform function lists now compose through the author cascade,
specified CSSOM serialization, computed matrix readback and the existing visual
layout, painting and hit-testing paths. Admitted translate, translateX, translateY
and zero-z translate3d functions, including standalone translateZ(0), retain
percentage reference-box dependence and
resolve em/rem lengths from the element's computed fonts. Explicit cancelling
lists still establish a transform containing block. Raw layout offsets and native
form ownership are preserved. General rotation, scaling, skew, perspective,
nonzero-z transforms, SVG transforms and transform animation remain partial or
unsupported; this does not establish general affine rendering compatibility.
Literal zero Z retains a non-none transform context and canonical function
serialization. Nonzero third coordinates stay unsupported even when floating
point conversion would underflow to zero.

Genuine translation-only matrix values can round-trip from computed style back
through the author style declaration, including direct assignment, setProperty,
Object.assign and cssText. The admitted matrix and zero-z, 2D-compatible matrix3d
forms retain canonical numeric serialization, explicit identity and translation
list composition through the existing geometry, painting and input consumers.
All nontranslation coefficients must match identity before numeric narrowing;
general affine, perspective and nonzero-z matrices remain unsupported. Existing
finite coordinate and source budgets remain. Offline App restoration, scrolling,
resize and native state checks do not establish live-site or general performance
acceptance.


The individual CSS `translate` property admits bounded one- or two-axis
length-percentage values and an optional zero third length. Its noninherited
cascade, explicit inheritance, variables and native style declaration paths
retain independent specified and computed values. Computed percentages remain
percentages; `transform` readback excludes the individual translation. The two
properties compose against the actual border reference box for visual geometry,
painting and input. Explicit zero translation still establishes a containing
block and stacking context. Nonzero z, unsupported length math and general
affine or projective transforms remain unavailable under the existing guards.


Calculated two-dimensional translation coordinates reuse the original bounded
typed length-percentage evaluator. calc() accepts the supported absolute and
font-relative length terms, percentages, typed addition/subtraction and
number multiplication/division. Computed values resolve font lengths while
retaining percentage dependence, including explicit zero percentages.
Transform list composition and the independent translate property use the
actual measured border box for painting, geometry and input. Specified
serialization retains calculated wrappers; computed single-unit values simplify.
Parsing storage/work and computed serialization are charged before allocation.
Viewport-relative vw/vh literals and calculated terms resolve against the actual
CSS viewport environment for both translation properties. Resizing recomputes
their absolute lengths; element percentages retain their separate reference.
Explicit inheritance retains the parent's computed viewport/font lengths.
Literal specified dimensions retain their units, while computed dimensions
serialize as absolute lengths. Missing or invalid viewport data does not invent
a size. Existing coefficient, used-value and resource guards remain in force.
Other viewport units, other math functions, calculated third coordinates and
general affine/3D/SVG transforms remain outside this slice.


Translation literals and calculated translation coordinates support the remaining
absolute length units `in`, `cm`, `mm` and `Q` through the existing finite native
pixel consumers. Specified values make these lengths absolute; percentages keep
their actual element reference box and supported font/viewport terms retain
their existing computation. Literal zero third coordinates stay exact, including
these units; genuinely nonzero Z, unsupported math and general affine, rotation,
3D, perspective, SVG and animation consumers remain partial or unsupported.
Local native/App checks cover geometry, pixels, trusted input, scrolling, resize,
native ownership and atomic refusal/recovery. No live-site or general speed
claim follows from these bounded checks.

Ordinary CSS literal lengths now share the fixed `in`, `cm`, `mm` and `q` ratios with the existing typed `calc()` evaluator for represented sizing, margin, padding, gap, inset and image-placement consumers. Font size, line height, border width and border spacing share the literal conversion. Property-specific negative-value rules, percentage reference contexts and existing finite coordinate and resource bounds remain. Native App regressions cover responsive panel geometry, pixels, trusted controls, preserved neighboring input, scroll and resize. Unsupported units, broader arithmetic and complete CSS Values coverage remain partial.

### Calculated line height

Finite `calc()` numbers retain unitless inheritance. Calculated absolute/font-relative lengths and percentages compute using the declaring element's final font size, including font shorthand and custom properties. Native style admission and layout share the typed evaluator; incompatible arithmetic, nonfinite results and resource refusals preserve existing guards. Negative calculated results clamp to zero. Represented `vw`/`vh` literal and calculated leading resolves against the actual CSS viewport and recomputes on resize. Lengths inherit after computation; missing or invalid viewport data retains unresolved terms with defining font and percentage contributions frozen. Other viewport units and math functions beyond the existing `calc()` subset remain unsupported. This does not establish full inline-layout or live-site acceptance.

Decoded HTML video frames share intrinsic-ratio and minimum/maximum used-size constraints with decoded images in normal and positioned layout. Definite axes, dimension attributes, border-box edges and definite containing-height percentages use the same solver; decorated boxes remain when content reaches zero. Focused native App checks cover an original locally decoded frame, style changes, input, links, scrolling and resizing. This does not establish poster loading, playback, audio, live-site compatibility or complete replaced-element sizing acceptance.

### Calculated font size

Font size shares the existing finite typed `calc()` length-percentage evaluator across literal declarations, custom properties, font shorthand and native font-size style admission. Percentages and `em` use the parent's computed size; `rem` uses the root metric, with the initial metric while computing the root itself. Represented `vw`/`vh` terms use the actual CSS viewport and recompute on resize. Inherited sizes retain their computed value. Missing reference metrics and resource refusals cannot publish a complete computed font size. Shorthand cache reuse funds parsing and recomputes element-relative metrics. Existing finite size bounds remain. Indexed CSSOM font shorthand expansion stays unsupported; other viewport units, additional math functions and complete typography and CSS Values acceptance remain outside this slice.

### Predefined ordered list markers

The existing list-marker path also formats decimal-leading-zero, lower-alpha, lower-latin, upper-alpha, upper-latin, lower-roman and upper-roman. Alphabetic markers use positive bijective numbering and decimal fallback for nonpositive values; Roman markers use the selected 1..3999 range and decimal fallback outside it. Leading-zero padding includes the negative sign. Literal, inherited, custom-property and native inline-style consumers share the finite value grammar. Custom counter rules, live alias target replacement, generated counter strings, speech and complete marker positioning remain partial.

### Text indentation

Ordinary horizontal block and inline-block text, and anonymous flex/grid text items, support signed length and percentage text-indent, including hanging and each-line, inherited computed lengths, custom properties and native inline style mutation. Soft wrapping and forced breaks select the affected line starts; normal text rendering, links, input and zoom share the resulting positions. Percentages use the individual block or assigned anonymous item inner width and contribute zero to the selected single-word block intrinsic calculation. Complex multi-line intrinsic sizing, broader table/flex/grid sizing, vertical and bidi start edges, word and letter spacing, punctuation hanging, resolved-style readback and complete text accessibility acceptance remain partial.


### Collapsed word spacing

Collapsed horizontal text supports normal and signed length/calc word-spacing, including computed inherited lengths, custom properties and native inline style mutation. The retained space owns its font and extra spacing across inline boundaries; wrapping and selected intrinsic summaries use the same collapsed gap while word glyph advances, tabs and zero/default behavior retain their existing metrics. Percentage word spacing is not supported. Retained non-ASCII word separators also receive signed spacing in the existing horizontal text paths. General Unicode line breaking, vertical/bidi text, complete shaping, resolved-style readback and full accessibility acceptance remain partial.

Horizontal text also admits normal and signed length/calc letter-spacing through inherited styles, custom properties and native inline style mutation. Pairs of existing printable ASCII, printable Latin-1 (excluding soft hyphen), and curly single/double quotation units receive spacing with native kerning and glyph coverage retained, no outer line-edge contribution, averaged adjacent inline values, signed caret geometry and selected intrinsic sizing. General grapheme boundaries, broader Unicode unit spacing, transparent formatting controls, bidi ordering, cursive elongation, complete shaping and ligatures, percentages, resolved-style readback, native form-editor typography and full accessibility acceptance remain partial.


### Preserved ASCII word spacing

Signed length word spacing also applies to retained ASCII spaces in horizontal pre, pre-wrap and break-spaces text, including preserved nowrap and runs containing Unicode text. Native font positions keep their original fractional advances and kerning while spacing moves later glyphs; bitmap fallback uses the same character positions for paint and hit testing. Preserved wrapping, tab stops, forced breaks and selected intrinsic summaries include the adjusted spaces. Default spacing retains the existing path. Retained no-break spaces and Ethiopic, Aegean, Ugaritic and Phoenician word separators receive the same extra spacing in existing collapsed and preserved horizontal text consumers. Zero-advance separators receive no extra spacing; fixed-width spaces and other punctuation retain their metrics. Percentage spacing, general Unicode line breaking and nonbreaking-unit behavior, typographic edge distribution, vertical/bidi text, complete shaping and full accessibility acceptance remain partial.


Live, read-only computed declarations expose `wordSpacing` and `letterSpacing`, including their CSS property names through `getPropertyValue`. Values come from the shared native cascade snapshot as signed absolute pixel lengths; normal word spacing resolves to `0px`, and zero letter spacing resolves to `normal`. Saved declarations follow supported font, viewport, variable, stylesheet and attribute changes. Unavailable font or viewport dependencies remain unavailable through inheritance; independent absolute values can recover. Snapshot completeness, connectivity, ownership and work/copy guards remain authoritative. Percentage spacing, general shaping and complete typography remain partial.


### Emergency wrapping of ASCII identifiers
Horizontal text supports inherited `overflow-wrap: normal | break-word | anywhere` and the legacy `word-wrap` name through native styles, inline CSSOM and live read-only computed declarations. Both names address one canonical declaration, including importance, order and removal. When white-space permits wrapping, supported ASCII alphabetic/numeric segments can break at native unit boundaries without changing DOM text or adding hyphens. Ordinary word boundaries retain priority, including supported ASCII words split across edge-free inline elements in normal and pre-line whitespace. Default normal overflow wrapping uses the same whole-word measurement at an existing collapsed-space opportunity, moving the word intact instead of overflowing the preceding line; a word wider than the available line remains unsplit under normal wrapping. Supported pre-wrap and break-spaces words use the same bounded inline suffix measurement at preserved whitespace opportunities, retaining spaces, tab advances and existing hanging behavior. Native fragment measurements preserve spacing and links before emergency breaks. Line breaks restart native font metrics and spacing, and nowrap modes remain unbroken. `anywhere` opportunities reduce supported ASCII min-content sizes; `break-word` retains the existing unbreakable minimum. Responsive clipped-label tests retain glyph pixels, input, links, scrolling and resizing. General Unicode/grapheme and language-sensitive breaking, CJK, bidi, cursive shaping, vertical text and complete typography/accessibility acceptance remain partial.

ASCII alphabetic-class symbols (`#`, `&`, `*`, `<`, `=`, `>`, `@`, `^`, `_`, grave accent and `~`) join letters and digits in the same bounded segment for placement, inline suffix previews and intrinsic widths. Ordinary whitespace opportunities retain priority across supported inline fragments. Default wrapping keeps an overlong segment intact; explicit emergency wrapping retains its existing unit-break policy. Native font spacing, link geometry and existing resource limits are preserved. Other punctuation classes and general Unicode line breaking remain outside this bounded subset.

In collapsed normal and pre-line text, precomposed Latin-1 letters U+00C0-U+00D6, U+00D8-U+00F6 and U+00F8-U+00FF join the admitted ASCII AL/NU segment. The same bounded decision drives ordinary placement, edge-free inline previews and selected intrinsic widths. Normal wrapping keeps the segment intact; explicit emergency policies keep their native unit breaks and min-content distinction. Storage and preview boundaries preserve UTF-8 scalars within the existing byte, shaping and traversal limits. U+00A0 non-breaking spaces also glue these collapsed segments across edge-free inline fragments. Preview, emergency fitting and selected intrinsic minima retain existing signed word spacing; explicit emergency wrapping remains available. In pre-wrap and break-spaces, these same admitted Latin-1 letters and NBSP use word-aware placement, edge-free inline previews, explicit emergency wrapping and selected intrinsic widths. Ordinary preserved spaces and tabs retain their opportunities, forced breaks and hanging distinctions; NBSP retains glue and signed spacing. UTF-8 run boundaries retain the existing byte ceiling. Broader preserved-whitespace Unicode wrapping, combining sequences, other Unicode classes and language-sensitive breaking remain partial. ASCII quotation mark U+0022 and apostrophe U+0027 also keep adjoining admitted segments continuous in normal, pre-line, pre-wrap and break-spaces. The same bounded decision drives inline previews, native signed spacing and selected flex/grid minima; explicit emergency wrapping retains its normal/anywhere/break-word distinction. Quotes do not suppress ordinary spaces, tabs or forced breaks. Broader punctuation, East Asian quotation context and language-sensitive quotation rules remain partial. Latin-1 alphabetic-class symbols U+00A6, U+00A9, U+00AC, U+00AE, U+00AF and U+00B5 also join these bounded segments in all four modes. They use the existing glyphs and metrics, shared inline previews and selected intrinsic minima; ordinary whitespace and explicit emergency policies retain their distinctions. Latin-1 ambiguous-class symbols (section, spacing diaeresis/cedilla, ordinal indicators, superscripts, vulgar fractions and multiplication/division signs) use default alphabetic continuity in these four modes, including shared previews and selected intrinsic minima. Existing glyph metrics, true whitespace and explicit emergency policies remain effective. Other Latin-1 classes, legacy East Asian tailoring and general Unicode line breaking remain partial.


### Bounded curly quotation continuity

Existing curly single and double quotation glyphs U+2018/U+2019/U+201C/U+201D retain default continuity with adjoining admitted Latin/ASCII text across inline fragments in normal, pre-line, pre-wrap and break-spaces. Shared placement, previews and selected flex/grid minima use the same bounded segment decision. Existing glyph metrics, real whitespace, forced breaks, explicit emergency wrapping and resource limits remain effective. General contextual punctuation, East Asian and language tailoring, shaping and full Unicode line breaking remain partial.

Decoded HTML images clip their content to the existing equal circular pixel-length radius at final size. Uniform used padding and uniform solid borders also derive the inner content curve from the same outer radius; their image-owned color or transparent border decoration follows that outer curve. Oversized radii normalize against final geometry, including later sizing. Object fitting, positioning, filtering and source alpha retain the existing sampler. Unequal edges, background images or non-border-box background clips retain their prior edge paths. Canvas, video, native controls, missing-image placeholders, percentage or elliptical radii remain outside this image admission. Curved hit testing and general descendant clipping remain partial.
