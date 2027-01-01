use std::{collections::HashSet, env, fs, io, time::Duration};

use axum::serve::ListenerExt;
use rmcp::{
    ServerHandler,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{Implementation, ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use serde::{Deserialize, Serialize};
use tokio::signal::unix::{SignalKind, signal};

#[derive(Default, Deserialize)]
struct Config {
    root: Option<String>,
    api_key: Option<String>,
}

fn setting(name: &str, fallback: Option<String>) -> Option<String> {
    env::var(name)
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| fallback.filter(|s| !s.is_empty()))
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct Search {
    query: String,
    #[serde(default = "default_limit")]
    max_results: i64,
}

fn default_limit() -> i64 {
    5
}

#[derive(Deserialize)]
struct Response {
    // A malformed hit should not prevent decoding the rest of the response.
    results: Option<Vec<serde_json::Value>>,
}

fn normalize(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn format_results(response: Response, limit: usize) -> String {
    let mut chunks = Vec::new();
    let mut seen = HashSet::new();
    for hit in response.results.unwrap_or_default() {
        let field = |name: &str| hit[name].as_str().unwrap_or_default().trim();
        let url = field("url");
        let mut lines = Vec::new();
        let title = field("title");
        if !title.is_empty() {
            lines.push(normalize(title));
        }
        if !url.contains(char::is_whitespace)
            && let Ok(parsed) = reqwest::Url::parse(url)
            && matches!(parsed.scheme(), "http" | "https")
        {
            if !seen.insert(parsed) {
                continue;
            }
            lines.push(url.to_owned());
        }
        let mut snippet = normalize(field("content"));
        if let Some((end, _)) = snippet.char_indices().nth(900) {
            snippet = format!("{}...", snippet[..end].trim_end());
        }
        if !snippet.is_empty() {
            lines.push(snippet);
        }
        if !lines.is_empty() {
            chunks.push(format!("{}. {}", chunks.len() + 1, lines.join("\n")));
            if chunks.len() == limit {
                break;
            }
        }
    }
    if chunks.is_empty() {
        "No web results found.".into()
    } else {
        chunks.join("\n\n")
    }
}

#[derive(Clone)]
struct WebSearch {
    client: reqwest::Client,
    endpoint: String,
    api_key: String,
    tool_router: ToolRouter<Self>,
}

impl WebSearch {
    async fn search(&self, request: &Search) -> Result<Response, String> {
        // Clients see these errors, so they leave out the upstream URL and reason phrase.
        let describe = |error: reqwest::Error| error.without_url().to_string();
        let response = self
            .client
            .post(&self.endpoint)
            .bearer_auth(&self.api_key)
            .json(request)
            .send()
            .await
            .map_err(describe)?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("the search service answered {}", status.as_u16()));
        }
        response.json().await.map_err(describe)
    }
}

#[tool_router]
impl WebSearch {
    /// Search the web for current information.
    /// Use this whenever the user asks about recent news, live events, weather,
    /// sports scores, prices, or any fact that could have changed recently.
    /// Returns the top results with title, URL and a snippet.
    #[tool]
    async fn web_search(
        &self,
        Parameters(mut request): Parameters<Search>,
    ) -> Result<String, String> {
        request.max_results = request.max_results.clamp(1, 10);
        // rmcp sends an Err as a tool result with `isError: true`.
        match self.search(&request).await {
            Ok(response) => Ok(format_results(response, request.max_results as usize)),
            Err(error) => Err(format!("Web search failed: {error}")),
        }
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for WebSearch {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new("ZeroRouter Web Search", env!("CARGO_PKG_VERSION")),
        )
    }
}

#[expect(deprecated, reason = "retain the ring provider used by reqwest 0.12")]
fn tls_provider() -> std::sync::Arc<rustls::crypto::CryptoProvider> {
    rustls::crypto::ring::default_provider().into()
}

fn search_roots() -> rustls::RootCertStore {
    // The scratch image has no platform certificate store.
    rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned())
}

fn search_client(roots: rustls::RootCertStore) -> reqwest::ClientBuilder {
    let mut tls = rustls::ClientConfig::builder_with_provider(tls_provider())
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    tls.alpn_protocols = vec![b"http/1.1".to_vec()];
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .timeout(Duration::from_secs(30))
        // ZeroRouter kept idle connections open for at least 180 seconds. Stay below that:
        // reuse skips a new TLS handshake, and we should let go before the other side does.
        .pool_idle_timeout(Duration::from_secs(150))
        .redirect(reqwest::redirect::Policy::none())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config: Config = match fs::read("config.json") {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Config::default(),
        Err(e) => return Err(e.into()),
    };
    let root = setting("ZEROROUTER_ROOT", config.root)
        .unwrap_or_else(|| "https://router.lucasarango.space".into());
    let server = WebSearch {
        client: search_client(search_roots()).build()?,
        endpoint: format!("{}/v1/search", root.trim_end_matches('/')),
        api_key: setting("ZEROROUTER_API_KEY", config.api_key)
            .ok_or("ZEROROUTER_API_KEY is not set (or provide config.json)")?,
        tool_router: WebSearch::tool_router(),
    };
    let mut terminate = signal(SignalKind::terminate())?;
    // A search reply is an SSE priming event, then the result. With Nagle's algorithm on,
    // the result waits for the client's delayed ACK of the first write, about 40 ms.
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port()?))
        .await?
        .tap_io(|stream| {
            // The connection still works without it, only slower.
            let _ = stream.set_nodelay(true);
        });
    // The container runs this as PID 1, where Linux ignores SIGTERM unless it is handled.
    axum::serve(listener, router(server))
        .with_graceful_shutdown(async move {
            terminate.recv().await;
            // Running searches may finish, but a client's open event stream never does.
            // Leave before Docker's 10 second limit.
            tokio::spawn(async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                std::process::exit(0);
            });
        })
        .await?;
    Ok(())
}

fn port() -> Result<u16, std::num::ParseIntError> {
    setting("PORT", None).map_or(Ok(8765), |p| p.parse())
}

fn router(server: WebSearch) -> axum::Router {
    let mut transport = StreamableHttpServerConfig::default();
    // Home Assistant uses the host's LAN address through the published Docker port.
    transport
        .allowed_hosts
        .extend(["10.0.0.244".into(), "mcp-web-search".into()]);
    let service = StreamableHttpService::new(
        move || Ok(server.clone()),
        LocalSessionManager::default().into(),
        transport,
    );
    // rmcp finishes closing the session before replying 202. Home Assistant's
    // MCP client only recognizes 200 or 204 as a successful DELETE.
    axum::Router::new()
        .route_service("/mcp", service)
        .layer(axum::middleware::map_response(
            |method: axum::http::Method, mut response: axum::response::Response| async move {
                use axum::http::{Method, StatusCode};
                if method == Method::DELETE && response.status() == StatusCode::ACCEPTED {
                    *response.status_mut() = StatusCode::OK;
                }
                response
            },
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode},
        routing::post,
    };
    use serde_json::{Value, json};

    // Each test owns its Tokio runtime, which drops the listeners on exit.
    async fn serve(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    async fn search_server(app: Router) -> WebSearch {
        test_server(search_roots(), format!("{}/v1/search", serve(app).await))
    }

    fn test_server(roots: rustls::RootCertStore, endpoint: String) -> WebSearch {
        WebSearch {
            client: search_client(roots)
                .no_proxy()
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap(),
            endpoint,
            api_key: "test-key".into(),
            tool_router: WebSearch::tool_router(),
        }
    }

    async fn mcp() -> (reqwest::Client, String) {
        let upstream = Router::new().route("/v1/search", post(|Json(body): Json<Search>| async move {
            if body.query == "fail" {
                return Err((StatusCode::SERVICE_UNAVAILABLE, "test-key"));
            }
            Ok(Json(json!({"results":[{"title":body.query,"url":"https://example.org","content":"snippet"}]})))
        }));
        let server = search_server(upstream).await;
        (
            server.client.clone(),
            format!("{}/mcp", serve(router(server)).await),
        )
    }

    fn initialize(client: &reqwest::Client, url: &str, host: &str) -> reqwest::RequestBuilder {
        client.post(url).header("host",host).header("accept","application/json, text/event-stream")
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
                "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}
            }}))
    }

    async fn result(response: reqwest::Response, id: u64) -> Value {
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.text().await.unwrap();
        let reply = body
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .filter_map(|data| serde_json::from_str::<Value>(data).ok())
            .find(|msg| msg["id"] == id)
            .unwrap_or_else(|| panic!("Missing response {id}: {body}"));
        assert!(reply.get("result").is_some(), "{reply}");
        reply["result"].clone()
    }

    #[tokio::test]
    async fn rejects_disallowed_host() {
        let (client, url) = mcp().await;
        let response = initialize(&client, &url, "other.invalid")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn mcp_session() {
        let (client, url) = mcp().await;
        let response = initialize(&client, &url, "mcp-web-search:8765")
            .send()
            .await
            .unwrap();
        let session = response.headers()["mcp-session-id"].clone();
        let info = result(response, 1).await;
        assert!(info["capabilities"]["tools"].is_object());
        let request = |method| {
            client
                .request(method, &url)
                .header("host", "mcp-web-search:8765")
                .header("accept", "application/json, text/event-stream")
                .header("mcp-session-id", &session)
                .header(
                    "mcp-protocol-version",
                    info["protocolVersion"].as_str().unwrap(),
                )
        };
        let post = |body: Value| request(reqwest::Method::POST).json(&body).send();
        let ack = post(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .await
            .unwrap();
        assert_eq!(ack.status(), StatusCode::ACCEPTED);
        let list = post(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}))
            .await
            .unwrap();
        assert_eq!(result(list, 2).await["tools"][0]["name"], "web_search");

        let call = |id, query: &str| {
            post(json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":"web_search","arguments":{"query":query}}}))
        };
        let hits = result(call(3, "rust").await.unwrap(), 3).await;
        assert_eq!(
            hits["content"][0]["text"],
            "1. rust\nhttps://example.org\nsnippet"
        );
        assert_eq!(hits["isError"], false);
        let failure = result(call(4, "fail").await.unwrap(), 4).await;
        assert_eq!(failure["isError"], true, "{failure}");
        let text = failure["content"][0]["text"].as_str().unwrap();
        assert!(
            text.starts_with("Web search failed: ") && text.contains("503"),
            "{text}"
        );
        assert!(!failure.to_string().contains("test-key"));

        let closed = request(reqwest::Method::DELETE).send().await.unwrap();
        assert_eq!(closed.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn search_limits_and_formats_results() {
        let app = Router::new().route("/v1/search", post(|headers: HeaderMap, Json(body): Json<Search>| async move {
            assert_eq!(headers["authorization"], "Bearer test-key");
            assert_eq!(body.max_results.to_string(), body.query);
            Json(json!({"results": [
                {"title": " a\n b ", "url": " https://example.org ", "content": "猫".repeat(901)},
                {"title": "Second", "content": null}
            ]}))
        }));
        let server = search_server(app).await;
        let first = format!("1. a b\nhttps://example.org\n{}...", "猫".repeat(900));
        for args in [
            json!({"query":"1","max_results":0}),
            json!({"query":"5"}),
            json!({"query":"10","max_results":50}),
        ] {
            let request = serde_json::from_value(args.clone()).unwrap();
            let expected = if args["query"] == "1" {
                first.clone()
            } else {
                format!("{first}\n\n2. Second")
            };
            assert_eq!(server.web_search(Parameters(request)).await, Ok(expected));
        }
    }

    #[tokio::test]
    async fn search_counts_only_usable_distinct_results() {
        let app = Router::new().route(
            "/v1/search",
            post(|| async {
                Json(json!({"results": [
                    null, 42, {}, {"title": " ", "url": false, "content": []},
                    {"url": "javascript:void(0)"},
                    {"title": "First", "url": " https://EXAMPLE.org ", "content": {}},
                    {"title": "Duplicate", "url": "https://example.org/"},
                    {"title": 3, "url": "https://example.org/?page=2", "content": " next\n page "},
                    {"title": "Beyond limit"}
                ]}))
            }),
        );
        let server = search_server(app).await;
        let request = Search {
            query: "rust".into(),
            max_results: 2,
        };
        assert_eq!(
            server.web_search(Parameters(request)).await.unwrap(),
            "1. First\nhttps://EXAMPLE.org\n\n2. https://example.org/?page=2\nnext page"
        );
    }

    #[tokio::test]
    async fn search_ignores_unusable_records() {
        let app = Router::new().route("/v1/search", post(|| async {
            Json(json!({"results": [null, [], {"url": "broken link", "title": "\t", "content": 1}]}))
        }));
        let server = search_server(app).await;
        let request = Search {
            query: "rust".into(),
            max_results: 5,
        };
        assert_eq!(
            server.web_search(Parameters(request)).await.unwrap(),
            "No web results found."
        );
    }

    #[tokio::test]
    async fn search_errors_leave_out_the_upstream_url() {
        let app = Router::new().route(
            "/private-path/v1/search",
            post(|Json(body): Json<Search>| async move {
                let status = StatusCode::from_bytes(body.query.as_bytes()).unwrap();
                (status, Json(json!({"results": []})))
            }),
        );
        let mut server = search_server(app).await;
        let root = server.endpoint.trim_end_matches("/v1/search").to_owned();
        server.endpoint = format!("{root}/private-path/v1/search");
        let search = |query: &str| Search {
            query: query.into(),
            max_results: 5,
        };
        for status in ["302", "503"] {
            let failure = server.web_search(Parameters(search(status))).await;
            let expected = format!("Web search failed: the search service answered {status}");
            assert_eq!(failure, Err(expected));
        }

        let unused = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        server.endpoint = format!("http://{}/private-path", unused.local_addr().unwrap());
        drop(unused);
        let failure = server.web_search(Parameters(search("200"))).await;
        let text = failure.unwrap_err();
        assert!(
            !text.contains("127.0.0.1") && !text.contains("private-path"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn search_reconnects_after_upstream_closes_an_idle_connection() {
        use hyper::{Response, server::conn::http1, service::service_fn};
        use hyper_util::rt::TokioIo;
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut server = search_server(Router::new()).await;
        server.endpoint = format!("http://{}/v1/search", listener.local_addr().unwrap());
        let accepted = Arc::new(AtomicUsize::new(0));
        let close = Arc::new(tokio::sync::Notify::new());
        let (connections, closing) = (accepted.clone(), close.clone());
        tokio::spawn(async move {
            loop {
                let (socket, _) = listener.accept().await.unwrap();
                connections.fetch_add(1, Ordering::SeqCst);
                let connection = http1::Builder::new().serve_connection(
                    TokioIo::new(socket),
                    service_fn(|_| async {
                        Ok::<_, std::convert::Infallible>(Response::new(
                            r#"{"results":[]}"#.to_owned(),
                        ))
                    }),
                );
                // Dropping the connection closes it without a `connection: close` header.
                tokio::select! {
                    _ = connection => {}
                    _ = closing.notified() => {}
                }
            }
        });

        let search = || async {
            let request = Search {
                query: "rust".into(),
                max_results: 1,
            };
            server.web_search(Parameters(request)).await
        };
        let found = Ok("No web results found.".to_owned());
        assert_eq!(search().await, found);
        assert_eq!(search().await, found);
        assert_eq!(accepted.load(Ordering::SeqCst), 1, "connection is reused");

        close.notify_one();
        // Let the close reach the client while its connection is idle.
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(search().await, found);
        assert_eq!(accepted.load(Ordering::SeqCst), 2, "search reconnects");
    }

    #[tokio::test]
    async fn search_over_https_requests_uncompressed_json() {
        use hyper::{Response, server::conn::http1, service::service_fn};
        use hyper_util::rt::TokioIo;
        use tokio_rustls::TlsAcceptor;

        let identity = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
        let cert = identity.cert.der().clone();
        let key = rustls::pki_types::PrivatePkcs8KeyDer::from(identity.signing_key.serialize_der());
        let tls = rustls::ServerConfig::builder_with_provider(tls_provider())
            .with_safe_default_protocol_versions()
            .expect("ring supports the default TLS versions")
            .with_no_client_auth()
            .with_single_cert(vec![cert.clone()], key.into())
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("https://{}/v1/search", listener.local_addr().unwrap());
        let upstream = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let stream = TlsAcceptor::from(std::sync::Arc::new(tls))
                .accept(socket)
                .await
                .unwrap();
            http1::Builder::new()
                .keep_alive(false)
                .serve_connection(
                    TokioIo::new(stream),
                    service_fn(|req| async move {
                        assert!(!req.headers().contains_key("accept-encoding"));
                        Ok::<_, std::convert::Infallible>(Response::new(
                            r#"{"results":[{"title":"secure"}]}"#.to_owned(),
                        ))
                    }),
                )
                .await
                .unwrap();
        });

        let mut roots = search_roots();
        assert!(!roots.is_empty());
        roots.add(cert).unwrap();
        let server = test_server(roots, endpoint);
        let request = Search {
            query: "rust".into(),
            max_results: 1,
        };
        let hits = server.search(&request).await.unwrap().results.unwrap();
        assert_eq!(hits[0]["title"], "secure");
        upstream.await.unwrap();
    }

    #[test]
    fn empty_results() {
        assert_eq!(
            format_results(Response { results: None }, 5),
            "No web results found."
        );
    }
}
