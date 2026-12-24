# Serving MCP clients

Home Assistant connects over streamable HTTP at `/mcp`. The server accepts known host names only and needs an API key to start.

## Sub-features

- Refuse a foreign `Host`.
- Open and close a session with the status codes Home Assistant accepts.
- Refuse to start without a key.

## How to get to it (user POV)

Add the server's `/mcp` URL to Home Assistant's MCP integration.

## Driving it with curl

Preconditions: the server answers `406`.

1. Open a session under four host names. Expect `403` for the first, then `200` three times.

   ```sh
   post() { curl -s -D - -o /dev/null -X POST -H "Host: $1" -H 'accept: application/json, text/event-stream' -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"verify","version":"1"}}}' "$URL" | tr -d '\r'; }
   for host in other.invalid mcp-web-search 10.0.0.244 localhost; do post $host | head -1; done
   ```

2. Close a session, then use it again. Expect `200`, then `404`.

   ```sh
   SESSION=$(post localhost | awk 'tolower($1) == "mcp-session-id:" { print $2 }')
   for method in DELETE GET; do curl -s -o /dev/null -w "$method %{http_code}\n" -X $method -H "mcp-session-id: $SESSION" -H 'accept: text/event-stream' "$URL"; done
   ```

3. Start without a key. Expect an error that names `ZEROROUTER_API_KEY`, and `exit 1`.

   ```sh
   docker run --rm $NAME; echo "exit $?"
   ```

## Gotchas

- A new host name for clients needs a change to `allowed_hosts` in `src/main.rs`.
- Home Assistant treats only 200 and 204 as a closed session.
