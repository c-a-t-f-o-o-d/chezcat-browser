<div align="center">

# Bundled public-suffix data

*Reviewed data with explicit provenance and freshness limits.*

[Home](../../README.md) · [Third-party notices](../../THIRD_PARTY_NOTICES.md) · [Notice and license](LICENSE-AND-NOTICE.md)

</div>

---

ChezCat's original lookup in `src/public_suffix.rs` embeds `rules.rs` at compile
time. No file beside the executable, network service, third-party Rust crate,
Java runtime, or downloaded feature pack is required. This directory contains
**data**, not copied browser or library implementation code.

## Provenance and freshness

The dataset is pinned to upstream Public Suffix List revision
`12c041cdee5e0c1f58bbb79e9b5bb8866d556023`, dated **2026-12-18**. The checked-in
`source.dat` is byte-identical to that revision, including its original comments
and MPL-2.0 header. Its SHA-256, Git blob, byte count, rule counts and source URL
are in `provenance.json`. This is a dated snapshot, not a promise that future
hosting boundaries are already covered; review and refresh it before later
distribution.

The previous May 2025 snapshot remains available as a separately identified
historical OpenJDK distribution archive in `tools/reference/public-suffix/`.
Its notice and hashes remain recorded, but it is no longer the source of the
built-in rule tables. `check_cookie_suffix_data.py` verifies both the new exact
source and the historical archive independently, and reports rule changes.
The new snapshot contains 6,953 ICANN and 3,658 PRIVATE rules without dropping
Unicode entries. Offline generation converts normalized Unicode labels to
ASCII Punycode using Python's standard library. This does not add runtime IDNA
conversion: the existing URL parser still requires ASCII/punycode.

## Algorithm and policy

Lookup uses bounded label iteration and binary searches over sorted arrays for
exact, wildcard, and exception rules. It has no allocation or recursive walk.
Both PSL sections affect cookies and schemeful site equality. Unknown suffixes
use the implicit one-label `*` rule. IP addresses are handled separately by the
cookie code. SameSite ignores ports but distinguishes HTTP from HTTPS.

The formal PSL algorithm has a documented wildcard-base ambiguity among libraries.
ChezCat treats a wildcard's base itself as public, matching libpsl's conservative
convention. In addition, a Domain cookie cannot widen beyond its originating
host's registrable site. A tenant cannot skip a nested private suffix by choosing
a higher parent that is not itself a listed suffix. These checks deliberately
prefer rejecting an unsafe broad scope to sharing it across registrations.

## Deliberate offline maintenance

To verify the checked-in representation:

```text
python tools/generate_public_suffix.py --check
python tools/check_cookie_suffix_data.py
```

The second command verifies pinned source hashes and both PSL sections, compares
changes against the retained historical archive, and checks a Python model
against original witnesses. When installed, a system libpsl development oracle
is loaded with the **same** data. This check
does not execute of ChezCat's Rust. Normal Cargo tests exercise the real lookup.
Neither development tool is used by the browser or required by ordinary builds.

For a later refresh, obtain a complete pinned `public_suffix_list.dat` from the
PSL project, preserve its license/comments, replace `source.dat`, and update
`provenance.json` with its revision/date/source hashes. Then regenerate offline,
review rule additions/removals and run the suffix and cookie tests. Retain the
historical archive under its original identity. No startup/background updater
is introduced.

Primary data/format sources:
- https://publicsuffix.org/list/
- https://github.com/publicsuffix/list/wiki/Format
- https://github.com/publicsuffix/list/commit/12c041cdee5e0c1f58bbb79e9b5bb8866d556023
