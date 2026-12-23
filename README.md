# mcp-web-search

Rust MCP server that gives Home Assistant's conversation agent a `web_search` tool backed by ZeroRouter `/v1/search`.

## Runtime

- Port: `8765` (HTTP MCP endpoint at `/mcp`)
- Environment:
  - `ZEROROUTER_ROOT` (default `https://zerorouter.fly.dev`)
  - `ZEROROUTER_API_KEY` (required unless `config.json` is provided)
- Image: `ghcr.io/aranlucas/mcp-web-search:v1.0.0`

## Local verification

Run `cargo test --locked` to test the MCP endpoint end to end against loopback
servers. It covers session setup and teardown, tool discovery, successful and
failed searches, and Host validation. No API key is needed. With a warm
Cargo cache the tests take under a second on Apple Silicon.

Run the remaining CI checks with rustfmt, Clippy and Docker Buildx (native
arm64 or emulation required for the image).

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
docker buildx build --platform linux/arm64 --provenance=false --output type=cacheonly .
```

These checks don't contact ZeroRouter or Home Assistant, run the image,
or publish a release.

Docker Compose configuration lives in the `aranlucas/homelab` repo (`hosts/mac-mini/homeassistant/compose.yaml`).

## Releases

Use Conventional Commits for PR titles because squash merges use the title.
A `feat:` or `fix:` on main lets release-please open or update a release PR.
Merging it creates the changelog, GitHub release and tag, and publishes the
arm64 image with both `vX.Y.Z` and `X.Y.Z` tags. To retry the image build,
run **Build and push image** manually on the release tag.
