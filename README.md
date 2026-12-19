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
