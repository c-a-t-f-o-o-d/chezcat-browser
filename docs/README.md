<div align="center">

# ChezCat documentation

*Find browser capabilities, measured results, build instructions and policies.*

[Home](../README.md) · [Roadmap](ROADMAP.md) · [Capabilities](CAPABILITIES.md) · [Compatibility](COMPATIBILITY.md)

</div>

---

## Start here

| Read | For |
| :--- | :--- |
| 🗺️ **[Roadmap](ROADMAP.md)** | Document foundations, language, rendering, platform priorities and future architecture |
| 📋 **[Capabilities](CAPABILITIES.md)** | Implemented behavior and current limitations |
| 🔑 **[Passwords](PASSWORDS.md)** | Local saved sign-ins, system verification, storage protection and current limits |
| 🎨 **[Themes](THEMES.md)** | 100 built-in themes, previews, favorites, seasonal artwork, and saved appearance choices |
| 🧪 **[Compatibility](COMPATIBILITY.md)** | Actual pinned application outcomes, separated by stage |
| 🏗️ **[Architecture](ARCHITECTURE.md)** | Ownership, processes, resources and rendering boundaries |
| 🔨 **[Build guide](BUILDING.md)** | Prerequisites, acceptance, local builds and verification |
| 📦 **[Development and releases](RELEASING.md)** | Focused development checks, milestone acceptance and release verification |
| 📐 **[Feature contracts](FEATURE_CONTRACTS.md)** | Browser behavior and compatibility expectations |
| 🧱 **[Standards and fixture inventory](HTML_FOUNDATION_COVERAGE.json)** | Pinned document-foundation standards and reference inputs |

## Policies and provenance

| Read | Scope |
| :--- | :--- |
| [License acceptance](LICENSE_ACCEPTANCE.md) | Explicit offline choice and minimal local receipts |
| [Contributing](../CONTRIBUTING.md) | Reports, evaluation and maintained-inclusion requirements |
| [Contributor privacy](CONTRIBUTOR_PRIVACY.md) | Private legal records and public credit boundaries |
| [Security policy](../SECURITY.md) | Sensitive reports and experimental-browser limitations |
| [Branding](BRANDING.md) | Trademark ownership, permission requests and attribution for modified builds |
| [Official branches and approvals](ENDORSEMENT_POLICY.md) | Requests, required scope and approval records |
| [Third-party notices](../THIRD_PARTY_NOTICES.md) | Separate licenses, data, runtimes and development inputs |
| [HTTPS trust](../trust/README.md) | Explicit trust stores and reviewed offline data refresh |
| [Public-suffix data](../data/public_suffix/README.md) | Pinned data, algorithm and freshness limitations |

## Source, evidence, and delivery

The README introduces the product. These pages serve different purposes: a planned
milestone is not implemented support, a source merge is not a new downloadable
release, and a component test is not a live-site outcome. Follow the exact source or
build identity attached to each result.

The latest published Windows prerelease is
[v0.86.0-alpha.1](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.86.0-alpha.1),
from tagged source `3844940eb17d3b8c1d812317144da0b15af27f82`. Its build-only workflow
compiled and packaged the source with tests and runtime qualification skipped.
The publication job downloaded all four assets and compared their bytes.
The [current release record](RELEASING.md#current-verified-release) links the
workflow and exact asset hashes; [release history](RELEASING.md#release-history)
preserves earlier deliveries and candidates.

**The document foundation is the active development priority.** The
[roadmap](ROADMAP.md#active-foundation-sequence) describes the HTML/XHTML sequence
and [wider language, rendering and platform work](ROADMAP.md#language-rendering-and-platform-priorities).
The [standards and fixture inventory](HTML_FOUNDATION_COVERAGE.json) records
reference inputs; it is not a current acceptance or completion report.

### Current reading path

| Question | Read next |
| :--- | :--- |
| **What should become usable next?** | The [roadmap](ROADMAP.md) connects document foundations, JavaScript, CSS, text, accessibility and platform APIs to the [P1–P6 browser capabilities](ROADMAP.md#current-product-sequence). |
| **What has changed in the engine?** | [Capabilities](CAPABILITIES.md) for current contracts and limits; the [changelog](../CHANGELOG.md#0860-alpha1) for the release-line summary. |
| **What has actually worked on a page?** | [Compatibility](COMPATIBILITY.md) records measured website, framework and original-fixture outcomes with their tested source identities. |
| **Which build should I run?** | [Build instructions](BUILDING.md) for local development; the [current release record](RELEASING.md#current-verified-release) for published downloads, qualification status and exact source identity. |

Website observations apply to their measured source and workload. A merged engine
change does not establish a new website or framework result.

Fully accepted milestones proceed through the checks in the
[release procedure](RELEASING.md).
