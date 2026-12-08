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

Contract 2, the same contract under its earlier names, is `spec/contract-v2.md` at tag `v0.6.0`, with its schemas, fixtures and examples.
Neither the host nor the conformance kit reads it any more.

## Fixtures

`fixtures/<kind>/valid/*.json` must validate.
`fixtures/<kind>/invalid/<code>.<name>.json` must fail with `<code>`, where `<code>` is `schema` or a rule code from section 11 of the specification.
`<kind>` is `manifest`, `status`, `lease` or `action-result`.

The Rust tests in `crates/traybay-contract/tests/fixtures.rs` run every fixture and example on every pull request, and fail when section 11 documents a rule no fixture covers.
Another implementation (an app's own reader, for example) can reuse the fixtures the same way.
