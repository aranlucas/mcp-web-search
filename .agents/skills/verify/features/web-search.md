# Web search

An assistant calls `web_search` with a query. The server asks ZeroRouter and returns numbered results with a title, a URL and a snippet.

## Sub-features

- Return up to `max_results` results, clamped to 1 to 10, with 5 as the default.
- Shorten long snippets without breaking characters.
- Report a failed search as a tool error, without the key.
- Reject wrong arguments.

## How to get to it (user POV)

Ask the assistant about something recent. It calls the tool.

## Driving it with MCP Inspector

Preconditions: the server answers `406` and the stub is running.

1. List the tools. Expect `web_search` and `exit 0`.

   ```sh
   inspect --method tools/list --strict; echo "exit $?"
   ```

2. Search. Expect `1. rust 1` and `2. rust 2`, each with its URL and snippet, then `"isError":false` and `exit 0`.

   ```sh
   search '{"query":"rust","max_results":2}' | tee "$EVIDENCE/search.json"
   ```

3. Try the limits. Expect 10, 1 and 5 in the last three stub lines, all with `Bearer verify-key`.

   ```sh
   for args in '{"query":"many","max_results":50}' '{"query":"few","max_results":-3}' '{"query":"usual"}'; do search "$args" > /dev/null; done; tail -3 "$EVIDENCE/stub.log"
   ```

4. Try empty and long results. Expect `No web results found.`, then the title `a b` and 900 characters followed by `...`.

   ```sh
   search '{"query":"empty"}' | grep '"text"'; search '{"query":"long"}' | grep -o '1\. a b\|猫\.\.\.'; search '{"query":"long"}' | grep -o 猫 | wc -l
   ```

5. Make the search fail with a 503 and with a redirect. Expect `"isError":true`, `Web search failed:` and `exit 5` both times, then `0` requests to `/elsewhere` and `0` keys.

   ```sh
   for query in fail moved; do search "{\"query\":\"$query\"}"; done | tee "$EVIDENCE/failed.json"
   grep -c elsewhere "$EVIDENCE/stub.log"; grep -c verify-key "$EVIDENCE/failed.json"
   ```

6. Send wrong arguments. Expect `"isError":true` and `exit 5` for both, and the same stub line count before and after.

   ```sh
   wc -l < "$EVIDENCE/stub.log"; for args in '{"query":7}' '{}'; do search "$args" 2>&1 | tail -4; done; wc -l < "$EVIDENCE/stub.log"
   ```

7. Stop the stub and search again. Expect `"isError":true` and `exit 5`, and the server still lists its tool.

   ```sh
   doctor && processes stop && search '{"query":"rust"}'; inspect --method tools/list | grep '"name"'
   ```

## Gotchas

- Step 7 ends the stub. Launch again before another search.
