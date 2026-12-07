# The Traybay contract

- [`contract-v3.md`](contract-v3.md): the specification, version 3.
- [`schema/`](schema): the JSON Schemas (draft 2020-12), normative for the shape of every document:
  - `manifest.schema.json`: the manifest an app installs.
  - `status.schema.json`: the status document an app serves or writes.
  - `action-result.schema.json`: the answer to an action or a pressure notice.
  - `lease.schema.json`: the host lease.
- [`examples/`](examples): manifests for VoiceDock, N8 Commentary, N8 Hotkeys and Lead Scraper.
  They describe each app as it will be once it adopts the contract, so some switches they name (such as `-Stop`) arrive with that adoption.
- [`fixtures/`](fixtures): documents every implementation is tested against.
- [`v2/`](v2), with [`v2/contract-v2.md`](v2/contract-v2.md): contract 2, the same contract under its earlier names, with its schemas, fixtures and examples.
  The host reads contract 2 apps from them until the bridge ends; the conformance kit does not check contract 2.

## Fixtures

`fixtures/<kind>/valid/*.json` must validate.
`fixtures/<kind>/invalid/<code>.<name>.json` must fail with `<code>`, where `<code>` is `schema` or a rule code from section 11 of the specification.
`<kind>` is `manifest`, `status`, `lease` or `action-result`.

The Rust tests in `crates/traybay-contract/tests/fixtures.rs` run every fixture and example on every pull request, and fail when section 11 documents a rule no fixture covers.
The same tests run on `v2/` against the frozen contract 2 crate.
Another implementation (an app's own reader, for example) can reuse the fixtures the same way.
