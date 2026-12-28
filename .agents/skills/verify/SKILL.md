---
name: verify
description: Verify mcp-web-search by building its container image and calling its web_search tool with the MCP Inspector CLI. Use before shipping a change to the tool, transport, config, Dockerfile or dependencies; skip for docs-only, test-only or release-config changes.
---

# Verify mcp-web-search

`cargo test --locked` covers the handlers in process. This drives the image that ships, the way an MCP client does. A loopback stub stands in for ZeroRouter, so no key is needed and nothing is searched. Run everything from the repository root in one shell (zsh or bash).

Never drive port 8765 on the host. The server always listens there, so a deployed copy may own it, and that copy has a real key.

## Launch

Needs Python 3, Docker, Node, `curl` and `lsof`. Every port is random and on loopback, so runs can share a machine. The image leaves out `config.json`, so a developer's key cannot get in. Not verified: Docker on Linux, where `host.docker.internal` may not reach a loopback stub.

```sh
valid_run() {
  [ -n "${RUN:-}" ] && [ -n "${EVIDENCE:-}" ] && [ -n "${OWNER:-}" ] &&
    [ "$(cd "$RUN" && pwd -P)" = "$RUN" ] && [ "$(cd "$EVIDENCE" && pwd -P)" = "$EVIDENCE" ] &&
    [ -f "$RUN/.verify-run" ] && [ ! -L "$RUN/.verify-run" ] && printf '%s\n' "search" "$RUN" "$EVIDENCE" "$OWNER" | cmp -s - "$RUN/.verify-run"
}
prepare() {
  RUN= EVIDENCE= OWNER=
  RUN=$(mktemp -d "${TMPDIR:-/tmp}/verify.XXXXXXXXXX") && [ -n "$RUN" ] && RUN=$(cd "$RUN" && pwd -P) &&
    EVIDENCE=${VERIFY_EVIDENCE:-$(mktemp -d "${TMPDIR:-/tmp}/verify.XXXXXXXXXX")} && [ -n "$EVIDENCE" ] && mkdir -p "$EVIDENCE" && EVIDENCE=$(cd "$EVIDENCE" && pwd -P) || return 1
  case "$EVIDENCE/" in "$RUN/"*) return 1;; esac
  OWNER=${RUN##*/}-$$
  printf '%s\n' "search" "$RUN" "$EVIDENCE" "$OWNER" > "$RUN/.verify-run" && valid_run || return 1
  : > "$RUN/procs" || return 1
  printf 'RUN=%q EVIDENCE=%q OWNER=%q\n' "$RUN" "$EVIDENCE" "$OWNER"
}
processes() {
  valid_run && python3 - "$RUN" "$$" "$@" <<'PYTHON'
import os, subprocess, sys, time
from pathlib import Path
run, shell, mode, *args = sys.argv[1:]
records = Path(run, "procs")
def read(*cmd):
    return subprocess.check_output(cmd, text=True, errors="replace").splitlines()
def check(ok):
    if not ok: sys.exit("Incomplete inspection or stale process identity")
def scan():
    rows = [line.split(None, 2) for line in read("ps","-ww","-axo","pid=,ppid=,lstart=,command=")]
    table = {pid: (parent, info) for pid, parent, info in rows}
    cwd = read("lsof","-nP","-a","-u",str(os.getuid()),"-d","cwd","-Fpn")
    dirs = {}
    for line in cwd:
        if line.startswith("p"): current = line[1:]
        if line.startswith("n/"): dirs[current] = line[1:]
    check({shell, str(os.getpid())} <= table.keys() & dirs.keys())
    check(records.is_file() and not records.is_symlink())
    saved = dict(line.split(" ",1) for line in records.read_text().splitlines())
    for pid in saved.keys() | (set(args) if mode == "check" else set()):
        if not pid: continue
        try: os.getpgid(int(pid))
        except ProcessLookupError: continue
        check(pid in table and (pid not in saved or table[pid][1] == saved[pid]))
    live = set()
    for pid, (parent, info) in table.items():
        if parent == shell and info.endswith(" "+run+"/stub.mjs") and info.split()[-2].split("/")[-1]=="node": live.add(pid)
    check(saved.keys() & table.keys() <= live)
    if mode == "check": check((not live or args[0] in live) and (args[0] not in table or args[0] in live))
    check(all(pid in live for pid,path in dirs.items() if (path+"/").startswith(run+"/")))
    if mode in ("record","require"): check(live == set(args) and len(args)==1)
    if mode == "require": check(set(saved) == live)
    if mode in ("record","stop"):
        records.write_text("".join(p+" "+table[p][1]+"\n" for p in live))
    return live
live = scan()
if mode == "empty": check(not live)
if mode == "stop":
    for pid in live:
        if pid in scan(): os.kill(int(pid), 15)
    for _ in range(30):
        if not scan(): break
        time.sleep(.2)
    else: sys.exit("Still running")
PYTHON
}
build_stub() {
  prepare || return 1
  NAME=verify-search:run-${RUN##*.}; STUB= URL= STUB_PORT= CID=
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
  const results = canned[query] ?? Array.from({ length: 12 }, (_, i) => ({
    ...hit(`${query} ${i + 1}`), url: `https://example.org/${i + 1}`
  }));
  res.end(JSON.stringify({ results }));
});
server.listen(0, "127.0.0.1", () => console.log("port", server.address().port));
JS
  docker build --label "verify=$RUN" --iidfile "$RUN/image" -t "$NAME" . > "$EVIDENCE/build.log" 2>&1 < /dev/null && echo built || return 1
}
build_stub
```

Continue only after `built`.

```sh
start() {
  valid_run && [ "$NAME" = "verify-search:run-${RUN##*.}" ] && [ -s "$RUN/image" ] || return 1
  : > "$EVIDENCE/stub.log" || return 1
  node "$RUN/stub.mjs" >> "$EVIDENCE/stub.log" 2>&1 & STUB=$!
  for i in $(seq 100); do grep -q '^port' "$EVIDENCE/stub.log" && break; sleep 0.2; done
  processes record "$STUB" || return 1
  STUB_PORT=$(awk '/^port/ { print $2 }' "$EVIDENCE/stub.log")
  [ -n "$STUB_PORT" ] && docker run -d --label "verify=$RUN" --cidfile "$RUN/main.cid" -p 127.0.0.1::8765 -e ZEROROUTER_API_KEY=verify-key -e ZEROROUTER_ROOT="http://host.docker.internal:$STUB_PORT" "$NAME" > /dev/null || return 1
  CID=$(cat "$RUN/main.cid") && binding=$(docker port "$CID" 8765/tcp) && [ "${binding%:*}" = 127.0.0.1 ] || return 1
  URL=http://$binding/mcp
  curl -s -o /dev/null -w '%{http_code}\n' --retry 20 --retry-delay 1 --retry-all-errors "$URL"
}
start
inspect() { npx -y @modelcontextprotocol/inspector@2.20.0 --cli --server-url "$URL" --stored-auth-only --format json "$@"; }
search() { inspect --method tools/call --tool-name web_search --tool-args-json "$1"; echo "exit $?"; }
```

Ready when curl prints `406` (a GET without an MCP `Accept` header).

## Doctor

Drive only if all three messages print. It changes nothing.

```sh
doctor() {
  valid_run && processes require "$STUB" && [ "$(cat "$RUN/main.cid")" = "$CID" ] &&
    binding=$(docker port "$CID" 8765/tcp) && [ "$URL" = "http://$binding/mcp" ] &&
    details=$(docker inspect -f '{{.State.Running}} {{.Image}} {{index .Config.Labels "verify"}}' "$CID") &&
    [ "$details" = "true $(cat "$RUN/image") $RUN" ] && echo "running our image" &&
    listener=$(lsof -nP -a -p "$STUB" -iTCP:"$STUB_PORT" -sTCP:LISTEN -Fn) && [ "$(printf '%s\n' "$listener" | sed '/^f/d')" = "$(printf 'p%s\nn127.0.0.1:%s' "$STUB" "$STUB_PORT")" ] && echo 'the stub is ours' &&
    config=$(docker inspect -f '{{.Config.Env}}' "$CID") && printf '%s\n' "$config" | grep -q "host.docker.internal:$STUB_PORT" && echo 'searches go to the stub'
}
doctor
```

## Drive

Follow the [feature map](features/README.md). Read `isError` and the text, not only the exit code.

## Evidence

`$EVIDENCE` holds the build, stub and server logs and the tool results. `stub.log` shows each request that reached upstream.

## Clean up

Use the Launch shell. If inspection fails, keep the run and evidence. Restore access and retry.

```sh
inventory() {
  local rows id owner
  rows=$(docker ps -a --no-trunc --filter "label=verify=$RUN" --format 'table {{.ID}}') || return 1
  [ "${rows%%$'\n'*}" = 'CONTAINER ID' ] || return 1
  IDS=()
  while IFS= read -r id; do
    [ "$id" != 'CONTAINER ID' ] || continue
    [[ "$id" =~ ^[0-9a-f]{64}$ ]] && owner=$(docker inspect -f '{{index .Config.Labels "verify"}}' "$id") && [ "$owner" = "$RUN" ] || return 1
    IDS+=("$id")
  done <<< "$rows"
  [ "$NAME" = "verify-search:run-${RUN##*.}" ] && rows=$(docker images --no-trunc --format 'table {{.ID}}' "$NAME") || return 1
  [ "${rows%%$'\n'*}" = 'IMAGE ID' ] || return 1
  IMAGE=
  if [ "$rows" != 'IMAGE ID' ]; then
    IMAGE=${rows#*$'\n'}
    [[ "$IMAGE" =~ ^sha256:[0-9a-f]{64}$ ]] || return 1
    owner=$(docker image inspect -f '{{.Id}} {{index .Config.Labels "verify"}}' "$NAME") && [ "$owner" = "$IMAGE $RUN" ] || return 1
  fi
}
clean() {
  local id
  valid_run && processes check "$STUB" && inventory || return 1
  if [ -s "$RUN/main.cid" ]; then
    id=$(cat "$RUN/main.cid") && [[ " ${IDS[*]} " = *" $id "* ]] && docker logs "$id" > "$EVIDENCE/server.log" 2>&1 || return 1
  fi
  processes stop || return 1
  for id in "${IDS[@]}"; do docker rm -f -v "$id" || return 1; done
  [ -z "$IMAGE" ] || docker image rm "$NAME" || return 1
  inventory && [ "${#IDS[@]}" = 0 ] && [ -z "$IMAGE" ] && processes empty || return 1
  python3 - "$STUB_PORT" "${URL%/mcp}" <<'PYTHON' || return 1
import socket, sys
for endpoint in filter(None, sys.argv[1:]):
    with socket.socket() as sock:
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        sock.bind(("127.0.0.1", int(endpoint.split(":")[-1])))
PYTHON
  valid_run && rm -rf "${RUN:?}" || return 1
  RUN=
  ls -d "$EVIDENCE"
}
clean
```

Expect the evidence path. On inspection failure, keep the shell and retry cleanup.

## Report

Give each command, its exit code and the result that proves the change. If the build or launch failed, quote `build.log` or `docker logs`. Say that ZeroRouter was a stub. The stub speaks plain HTTP, so only a search with the user's key proves the TLS roots.
