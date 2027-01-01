# Web search for Home Assistant

This Rust MCP server gives Home Assistant’s conversation agent a `web_search` tool. It forwards searches to [ZeroRouter](https://router.lucasarango.space/) at `/v1/search`.

![A brass magnifier brings one source into focus among a network of papers.](docs/images/cover.jpg)

## Runtime

- Port: `PORT`, default `8765` (HTTP MCP endpoint at `/mcp`)
- Environment:
  - `ZEROROUTER_ROOT` (default `https://router.lucasarango.space`)
  - `ZEROROUTER_API_KEY` (required unless `config.json` is provided)
- Image: `ghcr.io/aranlucas/mcp-web-search:v1.0.0`

Docker Compose configuration lives in the `aranlucas/homelab` repo (`hosts/mac-mini/homeassistant/compose.yaml`).

## Develop

`pnpm dev` runs `cargo run` through varlock and portless. Varlock reads `.env.schema` and gets
`ZEROROUTER_API_KEY` from the `/mcp-web-search` folder of our Infisical, using the
`infisical-personal-dev` Keychain login. Without that login, set `NO_INFISICAL=true` and put the key
in an ignored `.env.local` or in `config.json` as `api_key`. You can also set `root` in that file.
Nonempty environment variables take precedence. Start the portless proxy first (`portless proxy start --https`).

## Verify

No API key is needed. The image build needs native arm64 or emulation.

```sh
cargo test --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
docker buildx build --platform linux/arm64 --provenance=false --output type=cacheonly .
```

## Releases

Use Conventional Commits for PR titles. A `feat:` or `fix:` on main lets release-please open or update a release PR; merging it publishes the release and image. To retry the image build, run **Build and push image** manually on the release tag.

Run `pnpm install --frozen-lockfile` and `pnpm check` for Rust formatting, Clippy, the Rust tests, and the Vitest suite. The startup tests run the Rust binary from a temporary directory without credentials. They check that a missing or empty API key is rejected before the server starts listening. The shutdown test checks that SIGTERM lets a running search finish and then stops the server.
