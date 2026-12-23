# mcp-web-search

Rust MCP server that gives Home Assistant's conversation agent a `web_search` tool backed by ZeroRouter `/v1/search`.

## Runtime

- Port: `8765` (HTTP MCP endpoint at `/mcp`)
- Environment:
  - `ZEROROUTER_ROOT` (default `https://zerorouter.fly.dev`)
  - `ZEROROUTER_API_KEY` (required unless `config.json` is provided)
- Image: `ghcr.io/aranlucas/mcp-web-search:v1.0.0`

## Build

```sh
docker buildx build --platform linux/arm64 \
  -t ghcr.io/aranlucas/mcp-web-search:v1.0.0 --push .
```

Docker Compose configuration lives in the `aranlucas/homelab` repo (`hosts/mac-mini/homeassistant/compose.yaml`).

## Local verification

Run `./check.sh` with Rust, rustfmt and Clippy installed (about 7 seconds with
cached dependencies on an Apple Silicon Mac). It runs formatting, locked Clippy
and tests against loopback servers, plus a parallel Linux arm64 image build
with Docker Buildx (requires arm64 support or emulation). If Docker is missing
or offline, it reports the skipped build. It doesn't contact ZeroRouter or
Home Assistant, run the image, or publish anything.

## Releases

Use Conventional Commits for PR titles because squash merges use the title.
A `feat:` or `fix:` on main lets release-please open or update a release PR.
Merging it creates the changelog, GitHub release and tag, and publishes the
arm64 image with both `vX.Y.Z` and `X.Y.Z` tags. To retry the image build,
run **Build and push image** manually on the release tag.
