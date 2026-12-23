use std::{env, fs, io, time::Duration};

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
    results: Option<Vec<Hit>>,
}

#[derive(Deserialize)]
struct Hit {
    title: Option<String>,
    url: Option<String>,
    content: Option<String>,
}

fn normalize(value: Option<String>) -> String {
    value
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_results(response: Response, limit: usize) -> String {
    let mut chunks = Vec::new();
    for hit in response.results.unwrap_or_default().into_iter().take(limit) {
        let title = normalize(hit.title);
        let url = hit.url.unwrap_or_default();
        let mut snippet = normalize(hit.content);
        if let Some((end, _)) = snippet.char_indices().nth(900) {
            snippet = format!("{}...", snippet[..end].trim_end());
        }
        chunks.push(format!(
            "{}. {title}\n{}\n{snippet}",
            chunks.len() + 1,
            url.trim()
        ));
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
    async fn search(&self, request: &Search) -> Result<Response, reqwest::Error> {
        self.client
            .post(&self.endpoint)
            .bearer_auth(&self.api_key)
            .json(request)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
    }
}

#[tool_router]
impl WebSearch {
    /// Search the web for current information.
    /// Use this whenever the user asks about recent news, live events, weather,
    /// sports scores, prices, or any fact that could have changed recently.
    /// Returns the top results with title, URL and a snippet.
    #[tool]
    async fn web_search(&self, Parameters(mut request): Parameters<Search>) -> String {
        request.max_results = request.max_results.clamp(1, 10);
        match self.search(&request).await {
            Ok(response) => format_results(response, request.max_results as usize),
            Err(error) => format!("Web search failed: {error}"),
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

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config: Config = match fs::read("config.json") {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Config::default(),
        Err(e) => return Err(e.into()),
    };
    let root = setting("ZEROROUTER_ROOT", config.root)
        .unwrap_or_else(|| "https://zerorouter.fly.dev".into());
    let server = WebSearch {
        client: reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()?,
        endpoint: format!("{}/v1/search", root.trim_end_matches('/')),
        api_key: setting("ZEROROUTER_API_KEY", config.api_key)
            .ok_or("ZEROROUTER_API_KEY is not set (or provide config.json)")?,
        tool_router: WebSearch::tool_router(),
    };
    axum::serve(
        tokio::net::TcpListener::bind("0.0.0.0:8765").await?,
        router(server),
    )
    .await?;
    Ok(())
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
    use axum::{Json, Router, http::HeaderMap, routing::post};
    use serde_json::json;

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
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = WebSearch {
            client: reqwest::Client::new(),
            endpoint: format!("http://{}/v1/search", listener.local_addr().unwrap()),
            api_key: "test-key".into(),
            tool_router: WebSearch::tool_router(),
        };
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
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
                format!("{first}\n\n2. Second\n\n")
            };
            assert_eq!(server.web_search(Parameters(request)).await, expected);
        }
        task.abort();
    }

    #[test]
    fn empty_results() {
        assert_eq!(
            format_results(Response { results: None }, 5),
            "No web results found."
        );
    }
}
