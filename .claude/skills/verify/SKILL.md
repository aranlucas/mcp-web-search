---
name: verify
description: Verify mcp-web-search by running the server locally and calling its web_search tool with the MCP Inspector CLI. Use before shipping a change to the tool, transport, config or dependencies; skip for docs-only, test-only or release-config changes.
---

# Verify mcp-web-search

`cargo test --locked` covers the handlers in process. This drives the built binary the way an MCP client does, with a loopback stub in place of ZeroRouter, so no key is needed. Run everything from the repository root in one shell.

## Launch

The server always binds `0.0.0.0:8765`; the stub uses 8766. Both must be free, so two runs cannot share a machine. A `config.json` in the working directory fills in unset variables.

```sh
cargo build --locked
OUT=$(mktemp -d)
cat > $OUT/stub.mjs <<'JS'
import { createServer } from "node:http";
const hit = (title, content = "snippet") => ({ title, url: " https://example.org ", content });
createServer((req, res) => {
  let body = "";
  req.on("data", (chunk) => (body += chunk)).on("end", () => {
    console.log(req.method, req.url, req.headers.authorization, body);
    const { query } = JSON.parse(body);
    const canned = { empty: [], long: [hit(" a\n b ", "猫".repeat(901))] };
    const results = canned[query] ?? Array.from({ length: 12 }, (_, i) => hit(`${query} ${i + 1}`));
    res.writeHead(query === "fail" ? 503 : 200, { "content-type": "application/json" });
    res.end(JSON.stringify({ results }));
  });
}).listen(8766, "127.0.0.1");
JS
node $OUT/stub.mjs > $OUT/stub.log 2>&1 & STUB=$!
ZEROROUTER_API_KEY=x ZEROROUTER_ROOT=http://127.0.0.1:8766 target/debug/mcp-web-search > $OUT/server.log 2>&1 & SERVER=$!
curl -s -o /dev/null -w '%{http_code}\n' --retry 20 --retry-delay 1 --retry-connrefused http://127.0.0.1:8765/mcp
inspect() { npx -y @modelcontextprotocol/inspector@2.20.0 --cli --server-url http://127.0.0.1:8765/mcp --stored-auth-only --format json "$@"; }
search() { inspect --method tools/call --tool-name web_search --tool-args-json "$1"; }
```

Ready when curl prints `406` (a GET without an MCP `Accept` header). The server logs nothing on success.

## Drive

**Read the result text, not only the exit code.** A failed upstream search comes back as `isError: false` with text starting `Web search failed:`, so the Inspector exits 0.

1. `inspect --method tools/list --strict` exits 0 and lists `web_search`.
2. `search '{"query":"rust","max_results":2}'` returns exactly `1. rust 1` and `2. rust 2`, each with its URL and snippet.
3. `cat $OUT/stub.log` shows `POST /v1/search Bearer x` with the query and limit that reached upstream.

Then try to break it:

- `max_results` of `50` and `-3`: the stub log shows them clamped to `10` and `1`.
- `{"query":"empty"}` returns `No web results found.`
- `{"query":"long"}` returns title `a b` and 900 characters followed by `...`; a byte-based cut would panic on this text.
- `{"query":"fail"}` returns `Web search failed: ... 503` and never the key.
- `{"query":7}` and `{}` exit 5.
- `kill $STUB`, then search again: a `Web search failed:` text, and the server keeps answering `tools/list`.
- A foreign Host gets `403`: `curl -s -o /dev/null -w '%{http_code}\n' -X POST -H 'Host: other.invalid' http://127.0.0.1:8765/mcp`. Home Assistant connects as `10.0.0.244` or `mcp-web-search`; the same command with either must not print 403.
- For a config change, `env -u ZEROROUTER_API_KEY target/debug/mcp-web-search` exits 1 and names the missing variable.

For a Dockerfile or TLS change, also run `docker buildx build --platform linux/arm64 --provenance=false --load -t mcp-web-search:verify .` and repeat steps 1 and 2 against the container, with `-p 8765:8765` and `ZEROROUTER_ROOT=http://host.docker.internal:8766`. The stub speaks plain HTTP, so only a real search proves the TLS roots; that needs the user's ZeroRouter key.

## Clean up

```sh
kill $SERVER $STUB 2>/dev/null; docker image rm mcp-web-search:verify 2>/dev/null; rm -rf $OUT
```

## Report

Give each command, its exit code and the result text that proves the change. If the build or launch failed, quote the error from cargo or `$OUT/server.log`. State that ZeroRouter was stubbed.
