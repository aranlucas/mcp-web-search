---
name: verify
description: Verify mcp-web-search by building its container image and calling its web_search tool with the MCP Inspector CLI. Use before shipping a change to the tool, transport, config, Dockerfile or dependencies; skip for docs-only, test-only or release-config changes.
---

# Verify mcp-web-search

`cargo test --locked` covers the handlers in process. This drives the image that ships, the way an MCP client does. A loopback stub stands in for ZeroRouter, so no key is needed and nothing is searched. Run everything from the repository root in one shell (zsh or bash).

Never drive port 8765 on the host. The server always listens there, so a deployed copy may own it, and that copy has a real key.

## Launch

Needs Docker, Node, `curl` and `lsof`. Every port is random and on loopback, so runs can share a machine. The image leaves out `config.json`, so a developer's key cannot get in. Not verified: Docker on Linux, where `host.docker.internal` may not reach a loopback stub.

```sh
RUN=$(mktemp -d) && : > "$RUN/.verify-run" || RUN=; EVIDENCE=${VERIFY_EVIDENCE:-$(mktemp -d)}; mkdir -p "$EVIDENCE"; NAME=verify-web-search-$$
cat > "$RUN/stub.mjs" <<'JS'
import { createServer } from "node:http";
const hit = (title, content = "snippet") => ({ title, url: " https://example.org ", content });
const canned = { empty: [], long: [hit(" a\n b ", "猫".repeat(901))] };
const status = { fail: 503, moved: 302 };
const server = createServer(async (req, res) => {
  let body = "";
  for await (const chunk of req) body += chunk;
  console.log(req.method, req.url, req.headers.authorization, body);
  const { query } = JSON.parse(body);
  res.writeHead(status[query] ?? 200, { "content-type": "application/json", location: "/elsewhere" });
  if (query === "moved") return res.end();
  res.end(JSON.stringify({ results: canned[query] ?? Array.from({ length: 12 }, (_, i) => hit(`${query} ${i + 1}`)) }));
});
server.listen(0, "127.0.0.1", () => console.log("port", server.address().port));
JS
docker build --iidfile "$RUN/image" -t $NAME . > "$EVIDENCE/build.log" 2>&1 < /dev/null && echo built || echo "STOP: the build failed"
```

Continue only after `built`.

```sh
node "$RUN/stub.mjs" > "$EVIDENCE/stub.log" 2>&1 & STUB=$!
until grep -q '^port' "$EVIDENCE/stub.log" || ! kill -0 $STUB; do sleep 0.2; done; STUB_PORT=$(awk '/^port/ { print $2 }' "$EVIDENCE/stub.log")
docker run -d --name $NAME -p 127.0.0.1::8765 -e ZEROROUTER_API_KEY=verify-key -e ZEROROUTER_ROOT=http://host.docker.internal:$STUB_PORT $NAME > /dev/null
URL=http://$(docker port $NAME 8765/tcp)/mcp
curl -s -o /dev/null -w '%{http_code}\n' --retry 20 --retry-delay 1 --retry-all-errors "$URL"
inspect() { npx -y @modelcontextprotocol/inspector@2.20.0 --cli --server-url "$URL" --stored-auth-only --format json "$@"; }
search() { inspect --method tools/call --tool-name web_search --tool-args-json "$1"; echo "exit $?"; }
```

Ready when curl prints `406` (a GET without an MCP `Accept` header).

## Doctor

Drive only if all three messages print. It changes nothing.

```sh
[ "$(docker inspect -f '{{.State.Running}} {{.Image}}' $NAME)" = "true $(cat "$RUN/image")" ] && echo "running the image built from $(git rev-parse --short HEAD)"
[ "$(lsof -nP -tiTCP:$STUB_PORT -sTCP:LISTEN)" = "$STUB" ] && echo 'the stub is ours'
docker inspect -f '{{.Config.Env}}' $NAME | grep -q "host.docker.internal:$STUB_PORT" && echo 'searches go to the stub'
```

## Drive

Follow the [feature map](features/README.md). Read `isError` and the text, not only the exit code.

## Evidence

`$EVIDENCE` holds the build, stub and server logs and the tool results. `stub.log` shows each request that reached upstream.

## Clean up

```sh
docker logs $NAME > "$EVIDENCE/server.log" 2>&1
docker rm -f $NAME > /dev/null; docker image rm $NAME > /dev/null; kill $STUB 2> /dev/null; sleep 1
docker ps -a --filter name=$NAME -q; lsof -nP -iTCP:$STUB_PORT -iTCP:$(echo "$URL" | grep -oE '[0-9]+/' | tr -d /) -sTCP:LISTEN
[ -f "${RUN:?}/.verify-run" ] && rm -rf "$RUN"; ls "$EVIDENCE"; echo "evidence: $EVIDENCE"
```

Expect only the evidence list. A container ID or a listener above it means that something is still running.

## Report

Give each command, its exit code and the result that proves the change. If the build or launch failed, quote `build.log` or `docker logs`. Say that ZeroRouter was a stub. The stub speaks plain HTTP, so only a search with the user's key proves the TLS roots.
