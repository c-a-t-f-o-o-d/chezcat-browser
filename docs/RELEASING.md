<div align="center">

# Development and releases

*Source development, milestone acceptance and release delivery.*

[Home](../README.md) · [Roadmap](ROADMAP.md) · [Capabilities](CAPABILITIES.md) · [Documentation](README.md)

</div>

---

## Release policy

> [!IMPORTANT]
> **Prepare one named release for each fully accepted foundation or product milestone.**
> Acceptance requires the specified contracts, supported entry paths, integrations
> and negative or recovery checks to pass. Required failures and unrun cases keep
> the milestone open. An accepted milestone awaiting delivery remains eligible.
>
> For each accepted milestone, update the capability documentation, roadmap and
> changelog, select an unused version, and qualify the exact tagged source.
> Record the delivered source, assets and checksums after hosted package/runtime
> checks pass and published asset bytes match their recorded digests. Ordinary
> source PRs keep the current version.

| Activity | Normal path | Release required? |
| :--- | :--- | :--- |
| **Source development** | Short-lived `feat/`, `fix/`, `docs/`, or `security/` branch, coherent commits, PR and existing checks | No |
| **Integrated source** | Changes merged into `main` after focused development checks | No |
| **Development artifacts / dev channel** | Proposed roadmap work; not assumed operational | No |
| **Named release** | Accepted milestone or specific release request → final source → immutable tag → exact delivery gates | Yes |

[Routine verification](#contribution-and-routine-verification) · [Build-only prereleases](#build-only-prerelease-delivery) · [Tagged delivery](#exact-tagged-delivery)
· [Payloads](#payloads-and-identity) · [Failures](#when-a-check-fails)

## Development discipline

Use tested main and short-lived branches with PR integration and recorded checks.
Review records identify the checks and reviews actually performed, their scope
and any remaining limits. `release/` branches serve maintained parallel lines.

Ordinary commits retain the product version. Product and CSAPUL license versions
are independent. During 0.x, minor versions can change a stated interface; patch
versions preserve its contract except documented security necessities. Alpha/RC
contracts remain unstable. Persisted-data changes require migration/recovery
checks. See [feature contracts](FEATURE_CONTRACTS.md) and [capabilities](CAPABILITIES.md).

Source integration, green CI, development-runtime delivery and publication are
different states. Report only the state actually reached.

<a id="current-verified-release"></a>

## Current release

**[v0.87.0-alpha.1](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.87.0-alpha.1) is the current Windows x64 prerelease.**
The tag points to `3070b26db92347c771967a28dee7e152aa139ce9`.
The [release workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/51841027998) built the optimized executable,
packaged the runtime and source, and checked all four downloads against the
original files. **Tests and runtime qualification were skipped.** The manifest
records `qualification` as `not_run` and `passed` as `false`.

Extract the entire portable Windows ZIP and start `ChezCat.exe` or `Run.cmd`.
This release adds string lights that hang behind the tabs with a dimmer, lower tab and tool bars,
WOFF2, OpenType and variable web fonts with text shaping and right-to-left text,
broader SVG, MathML formulas, XML documents, Web Crypto, and wider security checks.
See the [release notes](../CHANGELOG.md#0870-alpha1).
Earlier website measurements retain their original source revisions.

### 0.87.0-alpha.1 assets

Published December 25, 2026 at 2:18:45 PM CST for source `3070b26db92347c771967a28dee7e152aa139ce9`.

| Asset | Bytes | SHA-256 |
| :--- | ---: | :--- |
| [ChezCat-windows-x64.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.87.0-alpha.1/ChezCat-windows-x64.zip) | 10,443,412 | `8633a6c105ed896d13238fd6ca8f5ec58eeab4c1481c5b1f19b6413134a0a07c` |
| [ChezCat-source.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.87.0-alpha.1/ChezCat-source.zip) | 14,994,798 | `fd1b1bfe9c82d949239b6fd577a2d9ce146d4a31ab4ed99966691daf0db7b7ec` |
| [publication.json](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.87.0-alpha.1/publication.json) | 8,200 | `8cd25a5d8f715d777cf66af9f032e3f08199d5ff01663bcfd8612729d6569f88` |
| [SHA256SUMS](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.87.0-alpha.1/SHA256SUMS) | 261 | `801825879be9179896d177c09047336c86e15df3127792dc02603d42d1e4f824` |

## Release history

Earlier deliveries and validation candidates retain their original source,
workflow results and immutable assets or tags. Their outcomes do not describe
the current release.

<details>
<summary><strong>Earlier releases and validation candidates</strong></summary>

### 0.86.0-alpha.1 assets

Published December 15, 2026 at 9:29:55 AM CST for source `3844940eb17d3b8c1d812317144da0b15af27f82`.

| Asset | Bytes | SHA-256 |
| :--- | ---: | :--- |
| [ChezCat-windows-x64.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.86.0-alpha.1/ChezCat-windows-x64.zip) | 8,310,445 | `bf7c301ea1b577abc691726f8084ba0325c68912f40356f1201853f0f816d445` |
| [ChezCat-source.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.86.0-alpha.1/ChezCat-source.zip) | 12,676,180 | `e250b33ab709980b157ac118f73793b61d699080e7c4793d623f7bc293be26b6` |
| [publication.json](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.86.0-alpha.1/publication.json) | 2,976 | `d2a86190fd46da61207e3427ba452820ec8897970e92e5c6bd8fec91ee8356e9` |
| [SHA256SUMS](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.86.0-alpha.1/SHA256SUMS) | 261 | `79e2fdc9984decd334b1a21b2a36e94712c873f4db6e0686e7dd6fe4d17902f9` |

### 0.85.0-alpha.2 assets

Published December 13, 2026 at 12:17:35 PM CST for source `5ec40292d4b34d80e7d508ea8cd3bcf64cc6bc07`.

| Asset | Bytes | SHA-256 |
| :--- | ---: | :--- |
| [ChezCat-windows-x64.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.85.0-alpha.2/ChezCat-windows-x64.zip) | 7,992,408 | `46e72a55a714990efd81fc931fa09da196a722f57c9fa0398f6db7e0048af765` |
| [ChezCat-source.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.85.0-alpha.2/ChezCat-source.zip) | 12,302,436 | `3eec58f6abcd20ad194f71f033792459f39dbacdba4c0337559b50a6b06866fc` |
| [publication.json](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.85.0-alpha.2/publication.json) | 8,243 | `0e769a2d9ccdb6f5a818cd71582313fb2f57743bcad9f278daa52688cead4a20` |
| [SHA256SUMS](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.85.0-alpha.2/SHA256SUMS) | 261 | `5490f3776ed811d0bdd8b3528c832af175beb8d682f4e7b4be87ba57a96da686` |

### 0.84.0-alpha.2

**[v0.84.0-alpha.2](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.84.0-alpha.2) was the verified Windows prerelease for this historical source.**
The immutable tag resolves to `6d545ccff02eef521744c9d2a94640d4be6fb502`. The
[tagged Windows workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47666365708) passed normal offline
qualification, the optimized build, package checks, extracted runtime startup and
App/input checks, and publication. All four independently downloaded assets matched
their recorded SHA-256 hashes. Independent static checks of the source export,
runtime manifest, Windows PE/resources and bundled payload also passed.

This cumulative release includes responsive native controls while document work
runs, smoother browser fonts, the cat-head bookmark icon, and expanded DOM and
JavaScript behavior since v0.83.0-alpha.3. It does not close the remaining
HTML/XHTML foundation requirements or establish new live-site compatibility
results. See the [release notes](../CHANGELOG.md#0840-alpha2).

## Published baseline

### Verified 0.84.0-alpha.2 assets

Published 2026-12-06T15:37:10Z for source `6d545ccff02eef521744c9d2a94640d4be6fb502`.
The sizes and hashes below describe the actual public downloads.

| Download | Bytes | SHA-256 |
| --- | ---: | --- |
| [ChezCat-windows-x64.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.84.0-alpha.2/ChezCat-windows-x64.zip) | 7,113,445 | `1c869a7c43be94a8ba530a15391e611d36e40739c20a735803c52c073ce7a8d1` |
| [ChezCat-source.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.84.0-alpha.2/ChezCat-source.zip) | 11,393,357 | `37ec573d2a09b092abaa8682ab125a6983c374aad1d59362eae383461e617720` |
| [publication.json](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.84.0-alpha.2/publication.json) | 6,051 | `4096def7cec102054991ac1af5c6deb5d1714a8f719ee4b9372ebc33c89bc902` |
| [SHA256SUMS](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.84.0-alpha.2/SHA256SUMS) | 261 | `e1e19f413dbb4f04160a656f79bc990284df0a0f78116b44b7e98e9d4aaf6145` |

### Historical 0.84.0-alpha.1 candidate

The immutable `v0.84.0-alpha.1` tag identifies
`9e0746513e58c4f3e52b654c1bfed096f6f6226b`. Its
[tagged Windows workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47661220025)
failed the normal native test gate: 10,021 passed and 8 failed. The optimized
build and publication did not run. No release assets were published, and the
failed tag remains unchanged.

### Verified 0.83.0-alpha.3 assets

Published 2026-12-03T21:31:57Z for source `526d6ec9c57601f03ab1df2df3374e31e657e4fa`.

| Download | Bytes | SHA-256 |
| --- | ---: | --- |
| [ChezCat-windows-x64.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.83.0-alpha.3/ChezCat-windows-x64.zip) | 6,677,107 | `22368a4ba26969599f44c2616839fca39d545fcfdbb3124671b87fae9262037e` |
| [ChezCat-source.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.83.0-alpha.3/ChezCat-source.zip) | 10,690,779 | `c152406c1eb1554241352ebc7859ef42d60b80450e0c5ff0a6276e2c0e4f57b2` |
| [publication.json](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.83.0-alpha.3/publication.json) | 7,509 | `967e82397792f2c336613003ebb78ae1f3b9d6312ce32d997b20c03949311ff0` |
| [SHA256SUMS](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.83.0-alpha.3/SHA256SUMS) | 261 | `ee46e14f197b236ce9f1b06634ef6cfaf328013a72453cd82de22bd842c41289` |

### Historical 0.83.0-alpha.2 candidate

The immutable `v0.83.0-alpha.2` tag identifies
`d47289c2ad686008742b0d4e1e3b2265ea287bfb`. Its
[Windows qualification workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47188070391)
reported 8,704 native test passes and 11 failures. The subsequent serial
diagnostic reached its 600-second timeout. Qualification and publication did
not complete, and no alpha.2 release assets were published.

### Historical 0.83.0-alpha.1 candidate

The immutable `v0.83.0-alpha.1` tag identifies
`00d2b7d473f38220952ea1b53a38e410d0004796`. Its
[Windows qualification workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47177359038)
failed when the outer test-capture process reached its 900-second timeout.
Qualification and publication did not complete, and no alpha.1 release assets
were published. The tag and failed workflow remain the historical record; they
do not establish a passing normal-suite or packaged-runtime result.

### Verified 0.82.0-alpha.4 assets

Published 2026-11-23T03:38:28Z for source `122d0b7de5988493481dc4bed168d01969eef488`.

| Download | Bytes | SHA-256 |
| --- | ---: | --- |
| [ChezCat-windows-x64.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.82.0-alpha.4/ChezCat-windows-x64.zip) | 5,973,478 | `9836529372b7add8d42b775aa8090fc87df7550925ff3f586739730b3dcf315b` |
| [ChezCat-source.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.82.0-alpha.4/ChezCat-source.zip) | 8,149,751 | `a70d23c6303d325d8194a553a4d921fcc8046c6953fe2a552cb949c3a265bbbf` |
| [publication.json](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.82.0-alpha.4/publication.json) | 2,967 | `1847f813d456781903056761aa9053a448f0a2f5d36199395d994e962c2f5a7d` |
| [SHA256SUMS](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.82.0-alpha.4/SHA256SUMS) | 261 | `96b86115862b91f132db39de9afc3ddff4b929cfe1fe71f7a9e3df9603fd989e` |

### Historical alpha.3 candidate

The immutable `v0.82.0-alpha.3` tag identifies `ff5740d3dba4f549c854996c32e28adb592a8959`.
Its [hosted normal qualification](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/45091960420)
failed with four failures and one ignored test. Publication was skipped. Later
corrections are part of the separately verified alpha.4 source and delivery.

<a id="current-release-candidate"></a>

### Historical alpha.2 candidate

The immutable `v0.82.0-alpha.2` tag identifies
`14134aba8ac2ab001c8ec13db77f68fa220b1400`. Its
[tagged Windows workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/44971512445)
failed at the normal native-test stage and also failed to produce the failure
summary. The precise native failure was not recorded. Build/package verification
was not reached, publication was skipped and **no alpha.2 release assets were
published**. The tag remains an unqualified historical candidate.

### Recorded deliveries and candidates

| Snapshot | Recorded outcome |
| :--- | :--- |
| **[v0.87.0-alpha.1](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.87.0-alpha.1)** | Build-only Windows prerelease from `3070b26db92347c771967a28dee7e152aa139ce9`. Compilation, packaging and publication completed; tests and runtime qualification were skipped. The publication job compared all four downloads with the packaged bytes. [Workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/51841027998) |
| **[v0.86.0-alpha.1](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.86.0-alpha.1)** | Build-only Windows prerelease from `3844940eb17d3b8c1d812317144da0b15af27f82`. Compilation, packaging and publication completed; tests and runtime qualification were skipped. The publication job compared all four downloads with the packaged bytes. [Workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/49574734101) |
| **[v0.85.0-alpha.2](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.85.0-alpha.2)** | Build-only Windows prerelease from `5ec40292d4b34d80e7d508ea8cd3bcf64cc6bc07`. Compilation, packaging and publication completed; tests and runtime qualification were skipped. The publication job compared all four downloads with the packaged bytes. [Workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/49144851596) |
| **v0.85.0-alpha.1** | Immutable candidate at `4d73775a01fb5e14b8b492ffd47b507f51705cfe`. The trust-data tool failed before compilation; no executables or release assets were produced. [Attempt](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/49143245304) |
| **[v0.84.0-alpha.2](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.84.0-alpha.2)** | Cumulative Windows prerelease from `6d545ccff02eef521744c9d2a94640d4be6fb502`. Hosted qualification, extracted runtime startup/App/input checks and publication passed; four public downloads and static payload checks independently verified. [Tagged workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47666365708) |
| **v0.84.0-alpha.1** | Immutable candidate at `9e0746513e58c4f3e52b654c1bfed096f6f6226b`. The normal native test gate reported 10,021 passes and 8 failures. Optimized build and publication did not run; no release assets. [Validation attempt](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47661220025) |
| **[v0.83.0-alpha.3](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.83.0-alpha.3)** | Cumulative Windows prerelease from `526d6ec9c57601f03ab1df2df3374e31e657e4fa`. Four public assets and the extracted runtime verified. [Tagged workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47204058346) |
| **v0.83.0-alpha.2** | Immutable candidate at `d47289c2ad686008742b0d4e1e3b2265ea287bfb`. The normal suite reported 8,704 passes and 11 failures; its serial diagnostic timed out. Qualification and publication did not complete. No release assets. [Validation attempt](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47188070391) |
| **v0.83.0-alpha.1** | Immutable candidate at `00d2b7d473f38220952ea1b53a38e410d0004796`. The outer test-capture process reached its 900-second timeout; qualification and publication did not complete. No release assets. [Validation attempt](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47177359038) |
| **[v0.82.0-alpha.4](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.82.0-alpha.4)** | F00 baseline from `122d0b7`. Four public assets and the extracted runtime verified. [Tagged workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/45105047981) |
| **v0.82.0-alpha.3** | Immutable F00 candidate `ff5740d`. Hosted normal qualification failed; publication was skipped. [Validation attempt](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/45091960420) |
| **v0.82.0-alpha.2** | Immutable candidate at `14134aba8ac2ab001c8ec13db77f68fa220b1400`. Normal Windows test stage failed; failure-summary reporting also failed. Packaging was not reached and publication was skipped. No release assets. [Validation attempt](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/44971512445) |
| **[v0.82.0-alpha.1](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.82.0-alpha.1)** | Published from `f2e1823266a7c08c89bce7293572d801da62053c`. All four downloads matched their public digests. Both archives and the release notes passed verification. The extracted browser started and completed the App input journey. [Tagged workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/44400222193) |
| **[v0.81.0-alpha.3](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.81.0-alpha.3)** | Published from `57cc1d5`; runtime/source ZIPs, `publication.json` and `SHA256SUMS` all downloaded and verified, including extracted runtime checks |
| **v0.81.0-alpha.2** | Published from `36adf20`, with runtime/source ZIPs, `publication.json`, `SHA256SUMS`, and downloaded/extracted verification |
| **v0.81.0-alpha.1** | Immutable validation candidate; runtime documentation-link failure stopped publication. Tag retained, no release assets published |
| **Earlier published releases** | Keep their original source, assets, licensing and valid grants unchanged |

Independent checks of the downloaded v0.82.0-alpha.1 runtime also verified PE identity,
the actual on-wire HTTP User-Agent, CLI help, and displayed About information
with its captured Copy payload. Earlier release rows retain their original identities.

The [alpha.2 release](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.81.0-alpha.2)
was a one-time catch-up for finite B2 and integrated prerequisites. Its completed
delivery does not authorize another release or retroactively include newer source.

</details>

## Contribution and routine verification

For a development PR, compile where relevant and run the affected reproduction or
focused tests, including a negative check for a changed security or resource
boundary. Reuse applicable results for unchanged code. A structural change alone
does not require the full native suite. Optional release qualification binds
its results to the exact selected source.

<a id="local-windows-qualification-before-tagging"></a>

### Build-only prerelease delivery

Experimental prereleases now default to **build and package, with tests skipped**.
The release workflow compiles the selected public source, packages the Windows
executable and source ZIP, and publishes `publication.json` and `SHA256SUMS`.
It does not run the normal suite, trust-data regeneration, PE qualification,
headless journeys, an extracted application run, or a local Windows session.
The manifest records `qualification: "not_run"` and `passed: false`; a successful
build is not a runtime-validation result. Existing checked-in trust data is used
unchanged. Source/license identity and archive integrity remain part of packaging.

#### One workflow creates the tag and delivers the build

1. Merge the intended source, matching Cargo version, regenerated Windows
   resources, and versioned release notes into public `main`.
2. Record that merge's full commit SHA once. Later changes on `main` do not move
   the selected source.
3. Open **Actions → Build and publish tagged release → Run workflow**, select
   `main`, enter the unused `v<fullCargoVersion>` tag and that full SHA in
   `source_commit`, and leave **validate** unchecked.
4. The workflow creates the immutable tag, then builds and publishes in the same
   run. No local tag push, separate build machine, or manual packaging is needed.
5. Read the run result and published asset list. Update current download links
   only after the four assets exist. Preserve a failed tag and use a new version
   when changing its source.

For an existing tag, leave `source_commit` blank to retry the same source. A
supplied SHA must match an existing tag; tags are never moved or overwritten.
A tag created with GitHub's workflow token does not launch a second push run,
so the prepare, build, and publish jobs are explicitly connected in this run.
A normal authenticated `v*` tag push still starts the workflow automatically.

<a id="headless-release-validation"></a>

### Optional headless release validation

The **validate** input deliberately enables the existing full offline
qualification path, including its seven verification phases and extracted
runtime journey. Stable tags require that path. No separate full local Windows
run is required. A skipped check is never represented as a passing result, and
an older failed qualification attempt remains part of the release history.
Routine focused development checks and feature acceptance are unchanged.

Trusted maintainer branch and main pushes check committed snapshot paths and
private receipts, package version configuration and public summary privacy.
The separate external-evaluation workflow does not fetch or execute substantive
submissions: external intake remains reports-only until its permission/record
controls are operationally verified.

<details>
<summary><strong>🔐 External intake, permissions, and license acceptance</strong></summary>

Before substantive evaluation, verify exact-version C2 assent, private storage,
authority records, immutable submission identity and agreement digest. A dispatch
input or green run is not assent. Maintained inclusion separately requires an
executed assignment and countersigned Schedule A for the exact scope. Keep
signatures and identity records private under [contributor privacy](CONTRIBUTOR_PRIVACY.md).
Owner-controlled work needs no fictional outside signature; independent platform
and limited original bug-reproducer rights remain separate. See
[contributing](../CONTRIBUTING.md).

Build/test jobs use read-only permissions, pinned actions and hosted runners.
No secret-bearing privileged `pull_request_target` checkout or personal desktop
runner evaluates public submissions. External evaluation has no shared source
cache or downstream release promotion. CodeQL eligibility for CSAPUL is not assumed.

Before executing the browser, the maintainer release job runs
`python tools/accept_license.py --accept-license <approved-full-license-sha256>
--license-scope personal`, with `CHEZCAT_LICENSE_RECEIPT_DIR` pointing to an external
runner-temporary directory. This records only the owner's scoped authorization,
not outside contributor assent. Directory selection alone grants no acceptance.
Keep receipts out of logs, caches and artifacts. Extracted checks validate the
same exact terms; changed license text needs fresh affirmative acceptance.

</details>

## Exact tagged delivery

| Stage | Automatic action |
| :--- | :--- |
| **Select and tag** | Resolve an existing tag or create an unused matching tag at the supplied public-main commit. No checkout or project code runs with the tag-creation token. |
| **Build** | Compile the optimized Windows executable with the pinned Rust toolchain in a separate read-only job. Experimental prereleases skip tests by default. |
| **Package** | Export the exact committed source and selected runtime files, record source/compiler identities, and generate checksums. Mark skipped qualification explicitly. |
| **Publish** | A separate write-permission job compares the transferred hashes and remote tag, uploads the four assets, then downloads and compares the published bytes. |

These downloads are portable Windows and source ZIPs. No MSI or setup installer
is produced. Extract the runtime ZIP and run `ChezCat.exe` or `Run.cmd`.
Manual browser testing can be performed independently after delivery.

The operative CSAPUL 1.1 LICENSE digest remains
`34003a38eeb1db77472c307e23b5a5540c7625c50d9f0ea0dc7bacf6e5b9b749`.
Existing releases retain their exact supplied license and earlier valid grants.
Never rewrite their tags/assets to adopt later terms.

The tag/manual workflow has no daily schedule. One publication concurrency group
serializes manual/tag runs without canceling an in-progress release. Trusted branch
push CI is verification—not automatic release promotion. The tag-creation and publication jobs have
`contents: write` and execute no project code; build jobs/defaults remain
read-only. Pinned actions and exact inputs retain their existing requirements.

### GitHub signature verification

Before creating a release tag, check the exact merged commit's signature
verification on GitHub. A lightweight tag can refer directly to that verified
commit, as `v0.82.0-alpha.2` does. This records the commit signature; it does not
add a separate signature covering the tag name.

For a separately signed release designation, use an annotated tag signed by an
already configured key that GitHub recognizes, and check that tag's verification
status. An unsigned annotated tag has no tag signature even when its target
commit is signed. Keep existing release tags immutable.

The **Verified** badge concerns cryptographic identity. Passing the Windows
build, runtime, packaging and download checks is separate release evidence.
See [GitHub signature verification](https://docs.github.com/en/authentication/managing-commit-signature-verification/about-commit-signature-verification).

## Payloads and identity

| Payload | Required contents | Excluded |
| :--- | :--- | :--- |
| **Runtime ZIP** | Executable, matching pages/assets/trust, notices/data, LICENSE and containing-revision scope, acceptance/privacy/contribution policies, change summary, product docs, exact build identity | Receipts, profiles, private operations, unrelated workspace contents |
| **Source ZIP** | Buildable tracked source/resources/fixtures with applicable notices and source identity | Application binaries and private operations |
| **Public provenance** | Actual source/tag, compiler/payload identities, performed checks and checksums | Private logs; invented signing, certification or reproducibility claims |

Before publication, packaging binds the LICENSE bytes, tag/source identity and
selected runtime payload. An extracted offline journey runs only when full
qualification is enabled. Scope
contains exactly one
`Scope: containing-source-revision` and one matching `License-SHA256: <digest>`
line. Parentless snapshots are valid; old ancestry lists and withdrawn identities
are not release prerequisites. Do not recursively archive a development workspace.
Missing/draft/mismatched licensing or dirty source fails closed. The packager
does not publish; the workflow performs actual delivery.

Cargo, UI/help/User-Agent and Windows string metadata use the full release SemVer.
Windows numeric fields map MAJOR,MINOR,PATCH,0, each within 16 bits, with prerelease
labels in strings/tag. Historical version text is not rewritten. Source SHA,
clean state, compiler/target and payload hashes identify bytes; they do not certify
security or cross-SDK/linker bit-for-bit reproducibility.

## When a check fails

Record the failed stage, its concrete evidence and the resulting correction.
Preserve failed results and assertions; a diagnostic serial pass does not replace
a required normal result when full qualification is selected.

Delivery blockers include compilation or packaging failure, missing required acceptance,
an unresolved exposed high/critical runtime defect, unavailable publication access,
or package/download failure.
A no-source-change service rerun is recorded. Changed source needs a new unused
release version/tag, not replacement bytes under an old identity.

Reuse recorded licensing/publication decisions unless material facts change.
Absent exhaustive certification is not a substitute for concrete risk disposition.
Release notes state supported/deferred behavior, exact source/tag, assets and
SHA256SUMS. `publication.json` is descriptive evidence, not a signed attestation.
Later license changes need an explicit revision and scope/release record.
