// src/lib.rs
#![warn(clippy::all, clippy::perf, clippy::pedantic)]

use anyhow::{Result, anyhow};
use futures::{StreamExt, SinkExt};
use spin_sdk::http::{
    self, Headers, IncomingRequest, IncomingResponse, Method, OutgoingRequest, OutgoingResponse,
    ResponseOutparam, Scheme,
};
use spin_sdk::http_component;
use url::Url;

const BACKEND_URL: &str = "http://eks-mcp-api.monitoring.svc.cluster.local";
// const BACKEND_URL: &str = "http://[::1]:8080"; for local testing

#[http_component]
async fn handle_erik(request: IncomingRequest, response_out: ResponseOutparam) {
    // Dump environment variables for debugging
    // for (key, value) in std::env::vars() {
    //     eprintln!("ENV {key}={value}");
    // }

    // Dump request for debugging
    println!("Received request: {} {}", request.method(), request.path_with_query().unwrap_or_default());
    match (request.method(), request.path_with_query().as_deref()) {
        (Method::Get | Method::Post, Some(path)) if path.starts_with("/mcp") => {
            match proxy_streaming(request, response_out).await {
                Ok(()) => (),
                Err(e) => {
                    eprintln!("Proxy error: {e}");
                }
            }
        }
        _ => respond(405, response_out),
    }
}

async fn proxy_streaming(
    #[allow(unused_mut)]
    mut incoming_request: IncomingRequest,
    response_out: ResponseOutparam,
) -> Result<()> {
    let url = Url::parse(BACKEND_URL)?;

    // Create outgoing request with proper headers
    let outgoing_headers = Headers::new();

    // Forward important headers from incoming request
    for (key, value) in incoming_request.headers().entries() {
        match key.as_str() {
            "content-type" | "accept" | "authorization" | "user-agent" => {
                outgoing_headers.append(&key, &value).unwrap();
            }
            _ if key.starts_with("x-") => {
                outgoing_headers.append(&key, &value).unwrap();
            }
            _ => {}
        }
    }

    let outgoing = OutgoingRequest::new(outgoing_headers);

    // Set method
    if outgoing.set_method(&incoming_request.method()).is_err() {
        respond(500, response_out);
        return Err(anyhow!("Failed to set method"));
    }

    // Set path and query
    let path_and_query = incoming_request.path_with_query();
    if outgoing.set_path_with_query(path_and_query.as_deref()).is_err() {
        respond(500, response_out);
        return Err(anyhow!("Failed to set path"));
    }

    // Set scheme
    let scheme = match url.scheme() {
        "http" => Scheme::Http,
        "https" => Scheme::Https,
        scheme => Scheme::Other(scheme.into()),
    };
    if outgoing.set_scheme(Some(&scheme)).is_err() {
        respond(500, response_out);
        return Err(anyhow!("Failed to set scheme"));
    }

    // Set authority
    if outgoing.set_authority(Some(url.authority())).is_err() {
        respond(500, response_out);
        return Err(anyhow!("Failed to set authority"));
    }

    // Check if this is an SSE request
    let is_sse_request = incoming_request.method() == Method::Get &&
        incoming_request.headers().get(&String::from("accept"))
            .iter()
            .any(|v| v.eq_ignore_ascii_case("text/event-stream".as_bytes()));

    // Handle request body for POST requests
    if incoming_request.method() == Method::Post {
        let mut outgoing_body = outgoing.take_body();
        let mut in_stream = incoming_request.into_body_stream();

        while let Some(chunk) = in_stream.next().await {
            let chunk_data = chunk?;
            outgoing_body.send(chunk_data).await?;
        }
    }

    // Send request to backend
    let backend_response = http::send::<_, IncomingResponse>(outgoing).await?;

    // Prepare response headers
    let response_headers = Headers::new();

    // Forward all headers from backend response (skip forbidden ones)
    for (key, value) in backend_response.headers().entries() {
        // Skip potentially problematic headers that might be forbidden in WASM
        match key.as_str() {
            "connection" | "transfer-encoding" | "upgrade" => continue,
            _ => {
                let _ = response_headers.append(&key, &value);
            }
        }
    }

    // Override content-type for SSE if needed
    if is_sse_request {
        // Try to set SSE headers, but don't panic if they're forbidden
        let _ = response_headers.set(
            &String::from("content-type"),
            &[String::from("text/event-stream").into_bytes()],
        );
        let _ = response_headers.set(
            &String::from("cache-control"),
            &[String::from("no-cache").into_bytes()],
        );
        // Skip connection header as it might be forbidden in WASM context
    }

    // Create response
    let response = OutgoingResponse::new(response_headers);
    response.set_status_code(backend_response.status()).unwrap();

    // Handle response body
    let body_content = backend_response.into_body().await?;
    let mut out_body = response.take_body();
    out_body.send(body_content).await?;

    response_out.set(response);
    Ok(())
}

fn respond(status: u16, response_out: ResponseOutparam) {
    let response = OutgoingResponse::new(Headers::new());
    response.set_status_code(status).unwrap();
    response_out.set(response);
}