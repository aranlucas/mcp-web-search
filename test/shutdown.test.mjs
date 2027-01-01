import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { expect, it, onTestFinished } from "vitest";

const listen = async (handler) => {
  const server = createServer(handler).listen(0, "127.0.0.1");
  await once(server, "listening");
  onTestFinished(() => {
    server.close();
    server.closeAllConnections();
  });
  return server;
};

it("finishes a running search after SIGTERM, then exits despite an open stream", async () => {
  // Signal the binary itself: `cargo run` would not pass SIGTERM on.
  const binary = execFileSync(
    "cargo",
    ["build", "--quiet", "--locked", "--message-format=json"],
    { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 },
  )
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line).executable)
    .findLast(Boolean);

  const searching = Promise.withResolvers();
  const upstream = await listen((_, response) => searching.resolve(response));
  const placeholder = await listen();
  const port = placeholder.address().port;
  await new Promise((done) => placeholder.close(done));

  const server = spawn(binary, {
    cwd: tmpdir(),
    env: {
      ...process.env,
      PORT: String(port),
      ZEROROUTER_API_KEY: "test-key",
      ZEROROUTER_ROOT: `http://127.0.0.1:${upstream.address().port}`,
      NO_PROXY: "127.0.0.1",
    },
    stdio: "ignore",
  });
  onTestFinished(() => server.kill("SIGKILL"));
  const exited = once(server, "exit");

  const url = `http://127.0.0.1:${port}/mcp`;
  const headers = {
    accept: "application/json, text/event-stream",
    "content-type": "application/json",
  };
  const post = (message) =>
    fetch(url, {
      method: "POST",
      headers,
      body: JSON.stringify({ jsonrpc: "2.0", ...message }),
    });
  await expect
    .poll(() => fetch(url).then(() => true, () => false), { timeout: 10_000 })
    .toBe(true);
  const initialized = await post({
    id: 1,
    method: "initialize",
    params: {
      protocolVersion: "2025-06-18",
      capabilities: {},
      clientInfo: { name: "test", version: "1" },
    },
  });
  headers["mcp-session-id"] = initialized.headers.get("mcp-session-id");
  await initialized.text();
  await post({ method: "notifications/initialized" });
  const stream = await fetch(url, { headers });
  expect(stream.status).toBe(200);
  // The server ends this stream by exiting.
  stream.text().catch(() => {});

  const search = post({
    id: 2,
    method: "tools/call",
    params: { name: "web_search", arguments: { query: "rust" } },
  }).then((response) => response.text());
  const held = await searching.promise;
  server.kill("SIGTERM");
  // New connections are refused once the server has started to stop.
  await expect
    .poll(
      () =>
        fetch(url).then(
          () => false,
          () => true,
        ),
      { timeout: 2_000 },
    )
    .toBe(true);
  held.end(JSON.stringify({ results: [{ title: "finished" }] }));

  expect(await search).toContain("1. finished");
  // Docker kills a container that is still running 10 seconds after SIGTERM.
  const deadline = setTimeout(() => server.kill("SIGKILL"), 9_000);
  expect(await exited).toEqual([0, null]);
  clearTimeout(deadline);
}, 125_000);
