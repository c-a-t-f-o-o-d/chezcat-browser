<div align="center">

# Development and releases

*Source development, milestone acceptance and verified delivery.*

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
> Record the delivered source, assets and checksums after verifying the public
> downloads and extracted runtime. Ordinary source PRs keep the current version.

| Activity | Normal path | Release required? |
| :--- | :--- | :--- |
| **Source development** | Short-lived `feat/`, `fix/`, `docs/`, or `security/` branch, coherent commits, PR and existing checks | No |
| **Integrated source** | Changes merged into `main` after focused development checks | No |
| **Development artifacts / dev channel** | Proposed roadmap work; not assumed operational | No |
| **Named release** | Accepted milestone or specific release request → final source → immutable tag → exact delivery gates | Yes |

[Routine verification](#contribution-and-routine-verification) · [Tagged delivery](#exact-tagged-delivery)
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

## Current verified release

**[v0.83.0-alpha.3](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.83.0-alpha.3) is the current verified Windows prerelease.**
The immutable tag resolves to `526d6ec9c57601f03ab1df2df3374e31e657e4fa`. The
[tagged Windows workflow](https://github.com/c-a-t-f-o-o-d/chezcat-browser/actions/runs/47204058346) passed build and publication.
All four downloaded assets matched their recorded SHA-256 hashes. Source export,
runtime manifest, Windows PE/resources and the extracted offline App/input
journey were independently verified.

This cumulative release includes the updated native shell and zoom controls,
local password manager, and integrated HTML, DOM, forms, layout and JavaScript
improvements since v0.82.0-alpha.4. It does not close the remaining HTML/XHTML
foundation requirements or establish new live-site compatibility results.
See the [release notes](../CHANGELOG.md#0830-alpha3).

## Published baseline

### Verified 0.83.0-alpha.3 assets

Published 2026-12-03T21:31:57Z for source `526d6ec9c57601f03ab1df2df3374e31e657e4fa`.

| Download | Bytes | SHA-256 |
| --- | ---: | --- |
| [ChezCat-windows-x64.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.83.0-alpha.3/ChezCat-windows-x64.zip) | 6,677,107 | `22368a4ba26969599f44c2616839fca39d545fcfdbb3124671b87fae9262037e` |
| [ChezCat-source.zip](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.83.0-alpha.3/ChezCat-source.zip) | 10,690,779 | `c152406c1eb1554241352ebc7859ef42d60b80450e0c5ff0a6276e2c0e4f57b2` |
| [publication.json](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.83.0-alpha.3/publication.json) | 7,509 | `967e82397792f2c336613003ebb78ae1f3b9d6312ce32d997b20c03949311ff0` |
| [SHA256SUMS](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.83.0-alpha.3/SHA256SUMS) | 261 | `ee46e14f197b236ce9f1b06634ef6cfaf328013a72453cd82de22bd842c41289` |

## Release history

Earlier deliveries and validation candidates retain their original source,
workflow results and immutable assets or tags. Their outcomes do not describe
the current verified release.

<details>
<summary><strong>Earlier releases and validation candidates</strong></summary>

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
boundary. Reuse applicable results for unchanged code. Each release candidate
runs `tools/verify_offline.py` from clean Git source for the normal Windows suite,
optimized build, PE/resources/version/import checks, identity/packaging controls
and local App/input journeys.

The hosted workflow shows seven separate steps: preflight and license,
publication history, tooling controls, normal native tests, optimized build,
Windows executable structure, and local journeys with final qualification.
They share one fresh verification run and bind its source, tools and executable;
skipped, repeated, changed or failed phases cannot qualify a release. The local
no-argument command uses the same sequence. History inspection batches Git reads
and reuses immutable receipt checks only within that invocation.

Release qualification stops on a normal-suite failure without automatically
rerunning the full suite serially. The standalone capture command retains its
diagnostic retry; `--no-serial` disables it. Preserve normal failures and any
separately requested diagnostic results as distinct evidence.
Routine browser verification is offline. Public sites, physical desktop and audio
devices require separate scoped evidence.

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

```mermaid
flowchart TD
    REQUEST["Accepted milestone or specific release request"] --> SOURCE["Clean final source and version"]
    SOURCE --> TAG["New immutable matching tag"]
    TAG --> VERIFY["Offline tests and optimized build"]
    VERIFY --> PACKAGE["Exact runtime and source packages"]
    PACKAGE --> EXTRACT["Payload checks and extracted App journey"]
    EXTRACT --> PUBLISH["Separate publication job"]
    PUBLISH --> DOWNLOAD["Download and compare published bytes"]
```

A failed gate leaves delivery incomplete. Preserve the result and correct the
failure before publishing. A source change after tagging requires a fresh version
and matching tag.

| Step | Required action | Do not substitute |
| :--- | :--- | :--- |
| **1 · Prepare** | Finish the finite scope, review trust-boundary changes, and deliberately update version/resources and release notes | Automatic versioning after every feature |
| **2 · Bind source** | Validate the exact clean final commit, including merge identity; refresh main without force updates | Old build evidence relabeled as new source |
| **3 · Tag** | Create an unused immutable `v<fullCargoVersion>` tag on that source | Moving/reusing a tag after source changes |
| **4 · Build and package** | Existing `release.yml` checks the exact tag/license, runs offline gates, packages source/runtime/checksums and exercises extracted output | A locally staged ZIP treated as published |
| **5 · Publish** | Separate write-permission job checks transferred hashes and remote tag, creates the release, uploads explicit assets, downloads and compares their bytes | A source merge or successful upload attempt treated as verified delivery |

The operative CSAPUL 1.1 LICENSE digest remains
`34003a38eeb1db77472c307e23b5a5540c7625c50d9f0ea0dc7bacf6e5b9b749`.
Existing releases retain their exact supplied license and earlier valid grants.
Never rewrite their tags/assets to adopt later terms.

The tag/manual workflow has no daily schedule. One publication concurrency group
serializes manual/tag runs without canceling an in-progress release. Trusted branch
push CI is verification—not automatic release promotion. The publication job has
`contents: write` and executes no project code; ordinary jobs/defaults remain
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

Verify working/blob/ZIP LICENSE digests, tag/source agreement, complete payload and
an extracted offline journey. Scope contains exactly one
`Scope: containing-source-revision` and one matching `License-SHA256: <digest>`
line. Parentless snapshots are valid; old ancestry lists and withdrawn identities
are not release prerequisites. Do not recursively archive a development workspace.
Missing/draft/mismatched licensing or dirty/stale proof fails closed. The packager
does not publish; the workflow performs actual delivery.

Cargo, UI/help/User-Agent and Windows string metadata use the full release SemVer.
Windows numeric fields map MAJOR,MINOR,PATCH,0, each within 16 bits, with prerelease
labels in strings/tag. Historical version text is not rewritten. Source SHA,
clean state, compiler/target and payload hashes identify bytes; they do not certify
security or cross-SDK/linker bit-for-bit reproducibility.

## When a check fails

Record the failed stage, its concrete evidence and the resulting correction.
Preserve failed results and assertions; a diagnostic serial pass does not replace
the required normal result.

Release blockers include failed exact-source checks, missing required acceptance,
an unresolved exposed high/critical runtime defect, unavailable publication access,
or package/download failure.
A no-source-change service rerun is recorded. Changed source needs a new unused
release version/tag, not replacement bytes under an old identity.

Reuse recorded licensing/publication decisions unless material facts change.
Absent exhaustive certification is not a substitute for concrete risk disposition.
Release notes state supported/deferred behavior, exact source/tag, assets and
SHA256SUMS. `publication.json` is descriptive evidence, not a signed attestation.
Later license changes need an explicit revision and scope/release record.
