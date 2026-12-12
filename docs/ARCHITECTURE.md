<div align="center">

# Architecture and boundaries

*Original Rust. Explicit ownership. One shared path from bytes to pixels.*

[Home](../README.md) · [Roadmap](ROADMAP.md) · [Capabilities](CAPABILITIES.md) · [Compatibility](COMPATIBILITY.md)

</div>

---

## At a glance

| Area | Current design | Not implemented by this design |
| :--- | :--- | :--- |
| **Engine** | Original Rust networking, JavaScript, DOM, style/layout, software rendering, and selected media decoding | An embedded Chromium/Gecko/WebKit engine or external JavaScript/codec runtime |
| **Process model** | One Windows process with worker threads | A separate renderer process or OS renderer sandbox |
| **Ownership** | Browser-owned services, document-owned work, checked tab/window identities | Unrestricted page access to profiles or other tabs |
| **Graphics** | Software paint items presented through Windows APIs | A GPU rendering backend |
| **Execution** | Bounded interpreter jobs and cooperative cancellation | Complete ECMAScript, whole-process memory isolation, or guaranteed cancellation of blocking OS calls |

> [!WARNING]
> **Memory-safe language choices are not a browser sandbox.** FFI, cryptography,
> resource policies, aggregate memory, and availability still require review and
> negative testing. Isolation and GPU work are roadmap items, not current features.

## From bytes to pixels

```mermaid
flowchart TD
    SHELL["Native windows, tabs and input"] --> APP["App: navigation and page coordination"]
    APP --> LOADER["Bounded loader and resource workers"]
    LOADER --> INPUT["HTML, styles, images and fonts"]
    INPUT --> DOC["Tab worker: document, forms and style state"]
    DOC <--> JS["Original interpreter and branded host APIs"]
    JS --> REQUEST["Checked navigation and resource requests"]
    REQUEST --> APP
    DOC --> LAYOUT["Style and layout"]
    LAYOUT --> PAINT["Software paint items"]
    PAINT --> WINDOW["Native shell presents the completed frame"]
```

This is a component map, not a complete event-order diagram. App commits navigation
and history state; workers fetch or read bounded inputs; parsing builds document
and style state. Windows APIs provide native window/input/presentation and
low-level audio output. Browser engines, JavaScript execution, networking and
media decoding remain original implementations; embedded webviews, external
runtime executables and OS codec fallbacks are outside the design.

## Browser services and page ownership

Profile, downloads, and saved-history authorities are separate from page state.
App views retain owned snapshots and weak access handles: a view cannot extend an
authority's lifetime or perform final history shutdown. Saved-history settings
carry an original policy token and check the latest policy inside the existing
locked file transaction. Row selections retain the complete observed entry, so a
refreshed same-ID replacement cannot become the selected action.

The browser coordinator performs final history shutdown. Dropping an App does
not silently clear history or perform disk I/O.

### Sessions, tabs, and native windows

The Session core owns bounded collections of boxed Apps and adopts the initial
App's existing service authorities. Full tab/window identities combine a checked
process-wide Session generation and a nonreused local serial. Scoped callbacks
and typed wake messages avoid retaining App pointers in workers.

In a native session, each active document executes on its tab's worker.
The worker owns the DOM, form state, script realm and session-history stack.
It computes layout, hit geometry, inspector data and pixels from the same
document. The window thread owns browser controls and shared services. It can
accept input, switch tabs, and interrupt a page turn while a script or layout
is running. Document identity and generation travel with each request and
completion. The shell accepts a new frame only for its current document and
requested viewport.

Stop cancels the page through an independent signal, including when its command
queue is full. Fresh input can reserve one checked resume without overtaking
earlier work. A rejected replacement restores the committed document's existing
realm, timers and unsent resource deliveries; explicit Stop retires its pending
host effects. Navigation drains already submitted completions before changing
the document generation. This prevents a discarded completion from leaving a
resource or timer permanently pending in the browser coordinator.

Saved-password selection, vault access and native authentication remain on the
window thread. A successful one-shot grant can send a revocable fill command to
the document worker. Before assigning a secret, that worker checks the current
document, address, viewport and visible form destinations again, including after
username event handlers. Navigation or a changed input view revokes a pending
grant; a refused fill requires another explicit user action.

Closing an owner removes its routes before consuming its Box, retires source
tokens, and drops its realm/resource workers. The native shell binds checked
Session identities to real windows, tab chrome, shortcuts, and tab-pinned
inspectors. Native registry keys contain no App addresses; routing resolves the
current owner again after reentrant native operations. Guarded link intents admit
current, foreground/background-tab, and new-window actions. Named contexts,
script-opened windows, and wider accessibility remain outside this finite shell.

## Language and DOM boundaries

The interpreter is an original bounded implementation with realms, objects,
closures, promises/jobs, and browser host routing. Native handles require genuine
owner/receiver provenance. Main and supported child contexts have distinct
intrinsic roots; child DOM support is a deliberately limited read-only subset.
Node/Element ancestry does not fabricate every specialized immediate prototype.

The scripting Page owns one document realm. File/network work is handed to App
through bounded requests rather than performed by page callbacks on arbitrary
background threads. Main-document asynchronous XMLHttpRequest uses that native
request path with cancellation, origin/CSP and credential checks. It shares
the native buffered body encoders for Blob/File, URLSearchParams, and FormData.
The current HTML Document can supply a request body through the native HTML
serializer and UTF-8 encoding. GET and HEAD skip native body snapshots. Author
Content-Type values are retained subject to XHR charset normalization for string,
URLSearchParams, and HTML Document bodies. A foreign
request with unsafe methods or headers, or an upload listener, requires matching
preflight grants before sending actual request bytes. A cache miss sends
credential-free OPTIONS for the current destination. The native document worker
can reuse unexpired grants for the same origin, exact URL and credential scope.
Navigation retires those grants. Redirects still check local policy and either
match their own grants or send a new preflight. A single byte range
with an explicit start can use the CORS request-header safelist. Suffix,
multiple, and malformed ranges require an explicit preflight grant. Native upload
completion is queued when the transport finishes sending the request body.
Redirect replays do not duplicate the upload events. XHR can deliver
filtered final headers and bounded progress snapshots while an admitted
identity-coded body is arriving. Progress keeps the request and document
identity and exposes text decoded from the available bytes. A Blob response
retains the raw bytes. Its getter creates and caches a genuine Blob in the
request owner's realm after completion, using the final response MIME type. Each request owns
its timeout clock, started at the networking handoff. Active timeout updates
leave the HTTP hop and overall limits intact. Compressed responses are decoded
at completion. Body completion uses a
bounded buffer for text, ArrayBuffer, JSON and inert HTML Document responses.
Typed values are created lazily from the response bytes and retain their object
identity. The HTML response reuses the original detached parser and cannot start
scripts or subresource loads. Remaining work includes general Fetch, broader streaming,
child requests, template contents and inline SVG in HTML Document uploads, detached and XML
Document uploads, and XML Document parsing. Native Request values
resolve URLs against the relevant document, own guarded Headers and follow
native AbortSignals. Request and Response share buffered Body operations and
default readable-stream readers. Each branch tracks its own lock and disturbance.
Reader results use the existing Promise queue, and consuming or canceling the
last branch releases shared backing bytes. Native Blob values hold immutable
byte snapshots of string, buffer-view and Blob parts in the script storage
budget. The constructor and slice carry their own normalized media type.
Script-created File values inherit Blob and add a read-only name and modified
time. The name is script data and grants no access to host files. Slicing a
File produces a Blob without file metadata.
Script-created FormData retains ordered duplicate names, text values, and
native File entries. Blob entries create an in-memory File when needed.
The main-document FormData constructor collects current values from supported
successful controls without navigation or interactive validation. It fires a
trusted bubbling formdata event. The result includes listener changes and
preserves File identities in its own entry list. Recursive collection from the
same form is refused until dispatch finishes.

Window FormDataEvent construction requires a genuine FormData payload and
exposes the same object through the read-only formData attribute. Construction
does not dispatch the event. Script-initiated and native user submissions
dispatch trusted formdata before encoding the resulting entries for URL-encoded
GET and POST, plain-text POST, or multipart POST in the supported main-document
scripting path. Plain text uses UTF-8 and normalizes names and values to CRLF.
Multipart POST uses the bounded native FormData encoder when scripting is
enabled. With scripting disabled, submission streams supported native text
controls into a bounded multipart body. Both paths pass the matching boundary
to HTTP and session history. Script-created File entries come from memory.
The native user path delivers listener microtask checkpoints before sealing the
request. A password offer requires matching, unique fields in a URL-encoded POST.
Request and Response body reads produce native FormData from URL-encoded and
multipart form data using the same document-owned read lifecycle as Blob.
Multipart receiving reads the guarded native Content-Type and applies
byte-level boundary and part-header parsing. It converts text as UTF-8 and
preserves File bytes and entry order. A malformed part rejects the read
without exposing staged entries.
The entry list supports mutations and live iteration.
Native Request, Response, and supported Window Fetch uploads snapshot native
Blob and FormData inputs. FormData uses original UTF-8 multipart encoding with
ordered entries, CRLF and field-name escaping, and exact File bytes. The browser
chooses a fresh boundary and checks for collisions with the payload. A supplied
Content-Type stays subject to the existing header guard. Request.blob and
Response.blob create native results in the receiver's realm from the available
bytes and guarded Content-Type. Null bodies convert immediately. Receiving
responses finish on the terminal delivery task. Buffered and already-terminal
bodies lock when the read is admitted and complete on a later document
networking task. Retirement discards pending tasks and releases their input.
Response.redirect builds an inert response with immutable Location using the
factory realm's current API base URL and the native HTTP(S) URL parser.
Response.error uses the same bounded allocation path for its empty headers.
Blob.stream creates a fresh byte stream for an in-memory Blob or File.
The native default and BYOB reader constructors acquire the same stream
lock as getReader for Blob, Request and Response streams.
Headers, Request, and Response process the constructor arguments before
selecting the instance prototype. Subclasses and Reflect.construct retain
native branding, while a primitive new-target prototype falls back to the
interface prototype in the new target's realm. Fetch metadata and associated
objects still belong to the constructor's realm.

Supported native readable streams use their existing reader lock during async
iteration. Each iterator serializes next and return through intrinsic Promise
reactions. An early return releases the reader and cancels by default.
The preventCancel option releases the reader while preserving the source.
Native task retirement unlinks the private reader and discards stale read
reactions.

The programmable ReadableStream path accepts JavaScript value sources. Its
default controller owns a bounded queue and starts further pulls according to
the high-water mark or a pending read. The source callbacks run through the
existing JavaScript engine and Promise queue. Default readers and async
iterators share the stream's native lock and cancellation state. Programmable
byte controllers and Fetch streaming uploads are outside this path.

WritableStream queues value writes with a bounded high-water-mark strategy.
Its default writer owns the stream lock and uses native ready and closed
Promises. Sink callbacks start and complete through the browser Promise
queue in write order. The controller exposes a Window-owned AbortSignal,
and pending requests retire when their runtime discards asynchronous work.

Window readable streams can pipe into writable sinks with their native reader
and writer operations. Piping holds both locks, observes sink backpressure,
and propagates close, errors, or an AbortSignal using the selected pipe options.
Pipe continuations retire when an endpoint document detaches.

A programmable readable stream with a default controller can tee into two
native branches. The branches share chunk identity and advance the source as
either branch requests data. Their cancellations combine in branch order
before canceling the source, and pending tee work retires when its source or
branch document detaches. Byte-controller tee remains pending.

CountQueuingStrategy and ByteLengthQueuingStrategy preserve their converted
high-water marks and return size functions from the strategy's realm. Count
sizing returns one; byte sizing reads the chunk's ordinary byteLength property.
Default readers receive independent bounded chunks through document-owned
file-reading work. The browser shares host dispatch with buffered body
reads, while each stream keeps its own lock and cursor. Canceling a stream
releases its source. Releasing a reader rejects pending reads and leaves
unconsumed bytes available to a replacement reader. An in-memory Blob or File
also supports BYOB reads into fixed ArrayBuffer views. The queued read owns
the transferred buffer and returns a view of the filled range in the reader's
realm. The document that owns the Blob stream retains the read task.
It releases the buffer on refusal, cancellation, or retirement when
no result was published. Blob.text, Blob.arrayBuffer,
and Blob.bytes consume that immutable source over successive file-reading
tasks. Text uses UTF-8 with BOM handling and replacement. Binary results own
fresh storage in the Blob realm. Structured clone copies native Blob and File
snapshots through the shared graph used by inter-window messages, message ports
and session history. It preserves File metadata and graph identity and uses
native prototypes in the receiving realm. Buffered Request and Response body
streams also support BYOB reads into fixed ArrayBuffer views. A partial read
disturbs the body and advances its cursor. If the reader releases its lock, a
replacement reader starts at that cursor. Cloned bodies keep independent cursors.
Downloaded response streams also accept fixed-buffer BYOB reads. The oldest
pending BYOB read for each branch waits for its minimum or terminal delivery.
Reader release, cancellation, abort, and document retirement release pending
transfers while leaving unrelated branches under their own ownership.
Window Fetch requests with integrity metadata wait for the full decoded body
before handing a response to script. The native worker uses the browser's
existing strongest-digest verifier. A mismatch, null body, or opaque response
rejects the fetch. The request retains its origin and cancellation checks.
Window Fetch preserves valid extension method spelling in request lines,
CORS preflight fields, and preflight cache comparisons. Redirects either
replay the method and body or rewrite to GET under the existing status rules.
Host-file producers use a separate path.
Window FileReader reads an in-memory Blob or File as an ArrayBuffer, binary
string, decoded text, or Base64 data URL through the document's file-reading
queue. Text honors a BOM, then a recognized supplied encoding or MIME charset,
and defaults to UTF-8. Data URLs serialize valid Blob MIME metadata and escape
parameter values. Each reader owns its state, pending read
and result. Trusted progress events use normal EventTarget dispatch. Abort
and document retirement discard that reader's pending work and release its
staged bytes. Reentrant reads advance the reader's identity so obsolete
completion events cannot affect the next read.
Main-window Fetch supports same-origin
HTTP(S) GET, HEAD, POST, PUT, PATCH, DELETE and OPTIONS with explicit referrer
suppression. GET and HEAD in same-origin mode also accept an explicit
referrer policy with the active document URL or a checked same-origin Request
URL as the source. The native transport writes Referer separately from
author headers. The value omits credentials and fragments and uses the origin when the
serialized URL exceeds 4096 units. Admitted redirect responses can reduce
or suppress the next value. Later hops cannot restore discarded detail.
GET and HEAD in same-origin mode can inherit an established document policy
when the request leaves it unspecified. CORS and no-CORS GET and HEAD can
inherit an established no-referrer policy across origins. HTTPS CORS and no-CORS
GET and HEAD using the referring HTTPS document URL can inherit the document's
established policy. On cross-origin HTTPS hops, the transport applies both the source
policy's captured limit and the current redirect policy to the remaining URL. It
sends the full sanitized URL only for a policy that explicitly permits it.
An unsecured hop suppresses the field. A later hop cannot restore discarded detail.
The final response supplies
the initial policy. Parser-inserted HTML referrer metadata updates it for subsequent
parser startup callbacks. During ordered startup callbacks, eligible name and
content changes to already parsed connected metadata apply on commit. Their
effect persists through repeated snapshots of the same declaration until a
later parser declaration takes effect. Remaining parser declarations apply
before interactive readiness. After parsing, eligible connected name and
content changes and checked tree insertions apply referrer metadata on commit.
Detached metadata and removals leave the document policy in effect.
Eligible HTTPS CORS and no-CORS reads can also use an explicit Request or
RequestInit referrer policy from the active initiating document. The native
request keeps that authority across clones and checks the document generation
and origin at Fetch admission. A RequestInit reset discards the old authority.
An explicit URL must resolve to the initiating origin to supply its own value.
Parser-active insertions and referrer policy delivery through other sources remain future work.
Cross-origin requests using these methods are available in cors
mode. With same-origin credentials the native transport stops sending and
accepting cookies once the chain leaves the document origin, including if it
later returns. Include uses the same cookie policy. To expose an include CORS response, the server must
grant the serialized Origin and credentials explicitly. Preflight sends no
cookies, and CORS authorization and response filtering apply per hop.
The no-cors mode accepts GET, HEAD and POST through its restricted request
header guard. Same-origin responses remain basic until the chain crosses an
origin. Foreign hops require follow mode and send no preflight. Once a chain
crosses an origin, the resulting opaque response has status 0, empty status
text, URL and headers, a null body, and a false redirect flag. Document
connect-src, restrictive embedder policy, and resource policy at foreign
hops continue to apply. With an explicit no-referrer policy, non-GET and non-HEAD
requests outside cors mode send the protected value null for Origin while
retaining the real document origin for authorization. Supported strings,
URLSearchParams and binary views become bounded upload snapshots. On successful
snapshot admission, an inherited Request body becomes disturbed and its finite
source pipe reaches EOF. A clone retains its own body. This snapshot path leaves
the source intact on pre-abort or local admission refusal. Each redirect passes
the applicable origin and document policy checks. In follow mode the shared transport
applies method and header rewrites and replays buffered bytes for a permitted
method-preserving redirect. Error mode rejects redirect responses. Manual mode
returns a filtered opaque-redirect response with the original URL, status 0,
empty headers and status message, and a null body. Both modes stop before
contacting any redirect destination. The owning document settles a native
Promise with an immutable response header list. HEAD has a null body. For
supported response bodies, a worker
queues the header task separately and transfers charged byte snapshots to the
owning document. Default readers consume available identity-coded bytes in order
and wait for subsequent bytes. Whole-body operations wait for the terminal body.
Cloned responses retain independent reader positions. Abort rejects a pending
Fetch or errors the delivered body. Retirement discards late completion.

Supported inert documents and template contents retain distinct owners and stable
native identities. Checked clone/import, mutation observation and selected
same-identity promotion connect them to the displayed document. Newly created
inert Text nodes reserve their eventual native identities when backing is
available. Under native quota exhaustion they retain inert staging and refuse
direct promotion atomically; import copying remains supported. General inert
subtree cloning and broader owner transitions retain separate limitations.
Supported inert HTML/custom/style and SVG constructors also reserve native
identities; promotion rechecks current attributes and resource policy. These shared DOM paths can support authored Web Components
polyfills without advertising a native custom-element registry or complete Shadow
DOM. The current approach extends these paths; it does not require an architecture
rewrite before the selected component journey can progress.

UTF-16 language/host operations, modules and other APIs retain the specific
boundaries in [implemented capabilities](CAPABILITIES.md). Application results
belong in the [measured compatibility record](COMPATIBILITY.md).

## Resource and rendering boundaries

Networking uses original HTTP/TLS/certificate/cookie/URL code. Resource type,
origin, CSP, credentials, and local-root policies remain explicit. Unsupported
protocol or policy behavior is refused or documented; TLS revocation/CT and broad
browser conformance are not claimed. Cookie/public-suffix data has a separate
provenance and refresh lifecycle.

A supported CSS background URL retains its winning declaration's stylesheet owner
and final redirected base. Backgrounds reuse the image worker and resource
policies with separate binding slots and bitmap maps, keeping replaced-image
state and natural dimensions independent. Block decorations share layout, clip,
paint, and input-occlusion rules. Initial and callback-selected background work
participates in the real document-load checkpoint.

## Media pipeline

<details>
<summary><strong>🎞️ Decoding, clocks, and source retirement</strong></summary>

Local media uses original container/codec/sample code and real decoded frames or
samples. Source-retirement tokens, checked generations, and worker cancellation
prevent stale work from publishing. Native presentation/audio APIs do not replace
decoding.

The authored path supports one connected parser video, finite IVF/VP8 or Matroska
VP8/PCM16, native controls, source replacement, and genuine JavaScript
load/play/pause/currentTime operations. Sources keep separate in-root local-file
authority or an immutable document-owned HTTP(S) transaction context. Network
media uses complete bounded GET responses and the existing decoder/player,
without ranges or a separate runtime. Missing crossorigin retains exact-origin
policy; explicit authored modes use dedicated CORS/credential checks, sticky
redirect state, and normal cookie protections. Dynamic crossOrigin APIs remain
unsupported.

Standalone PCM and Matroska A/V have separate contracts. The finite VP8 profile
supports visible version-zero single-vector interframes with immutable YUV
references and transactional entropy/filter/segment updates. Each requested frame
replays from its preceding keyframe under shared work and packet limits; failed
or canceled work cannot publish reference state or stale pixels. Matroska video
follows the acknowledged PCM sample clock. Authored audio remains finite PCM16;
streaming, MSE, multiple players, and complete HTMLMediaElement behavior are not
implemented.

</details>

## Bounds and known limits

Work, retained data, collection sizes, and decoder allocations have explicit
bounds, with adjustable policies where implemented. Cancellation is cooperative;
outer process watchdogs remain necessary. These controls are not a whole-process
memory sandbox. Parser, codec, FFI, and aggregate-memory coverage need continued
negative testing and review.

| Planned direction | Readiness and boundary |
| :--- | :--- |
| **Performance measurements** | Compare successful, repeatable workloads before selecting optimizations. |
| **Restricted content processes** | Separate privileged services from untrusted content with validated bounded communication; multiple processes alone are insufficient. |
| **GPU compositing/presentation** | Preserve original rendering behavior and a software fallback; handle device loss. |
| **Video presentation** | Accelerate presentation and compositing of frames decoded by ChezCat; codec implementation remains in-house. |

These planned capabilities are recorded in the
[roadmap](ROADMAP.md#performance--architecture). Isolation and graphics backends
build on the existing service, document and rendering boundaries.
