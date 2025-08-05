// src/lib.rs
#![warn(clippy::all, clippy::perf, clippy::pedantic)]

use spin_sdk::http::{IntoResponse, Request, Response, Method};
use spin_sdk::http_component;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use serde_json::Value;

// Configuration
const EKS_MCP_AGENT_URL: &str = "http://eks-mcp-agent.monitoring.svc.cluster.local/analyze-alert";

// Alertmanager webhook structures
#[derive(Debug, Deserialize, Serialize)]
struct AlertManagerWebhook {
    #[serde(rename = "version")]
    version: Option<String>,
    #[serde(rename = "groupKey")]
    group_key: Option<String>,
    status: Option<String>,
    receiver: Option<String>,
    receivers: Option<Vec<String>>,
    #[serde(rename = "groupLabels")]
    group_labels: Option<HashMap<String, String>>,
    #[serde(rename = "commonLabels")]
    common_labels: Option<HashMap<String, String>>,
    #[serde(rename = "commonAnnotations")]
    common_annotations: Option<HashMap<String, String>>,
    #[serde(rename = "externalURL")]
    external_url: Option<String>,
    alerts: Vec<AlertManagerAlert>,
    #[serde(flatten)]
    extra: Option<HashMap<String, Value>>,
}

#[derive(Debug, Deserialize, Serialize)]
struct AlertManagerAlert {
    status: Option<String>,
    labels: Option<HashMap<String, String>>,
    annotations: Option<HashMap<String, String>>,
    #[serde(rename = "startsAt")]
    starts_at: Option<String>,
    #[serde(rename = "endsAt")]
    ends_at: Option<String>,
    #[serde(rename = "generatorURL")]
    generator_url: Option<String>,
    fingerprint: Option<String>,
    #[serde(flatten)]
    extra: Option<HashMap<String, Value>>,
}

// EKS MCP Agent expected format
#[derive(Debug, Serialize)]
struct AlertEvent {
    alert_id: String,
    alertname: String,
    cluster_name: String,
    namespace: Option<String>,
    severity: String,
    status: String,
    description: Option<String>,
    summary: Option<String>,
    labels: Option<HashMap<String, String>>,
    annotations: Option<HashMap<String, String>>,
    starts_at: Option<String>,
    ends_at: Option<String>,
}

impl AlertEvent {
    /// Transform an Alertmanager alert into the EKS MCP Agent format
    fn from_alertmanager_alert(alert: &AlertManagerAlert, webhook_status: &str) -> Self {
        let empty_labels = HashMap::new();
        let empty_annotations = HashMap::new();
        let labels = alert.labels.as_ref().unwrap_or(&empty_labels);
        let annotations = alert.annotations.as_ref().unwrap_or(&empty_annotations);

        // Extract key information with sensible defaults
        let alertname = labels.get("alertname")
            .map(|s| s.clone())
            .unwrap_or_else(|| "UnknownAlert".to_string());
        let cluster_name = labels.get("cluster")
            .or_else(|| labels.get("cluster_name"))
            .map(|s| s.clone())
            .unwrap_or_else(|| "unknown-cluster".to_string());
        let namespace = labels.get("namespace").cloned();
        let severity = labels.get("severity")
            .map(|s| s.clone())
            .unwrap_or_else(|| "unknown".to_string());

        // Use fingerprint as alert_id, fallback to generated ID
        let alert_id = alert.fingerprint.clone()
            .unwrap_or_else(|| format!("{}_{}", alertname, std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()));

        // Get description and summary from annotations
        let description = annotations.get("description").cloned();
        let summary = annotations.get("summary").cloned();

        // Use alert status or webhook status
        let status = alert.status.clone().unwrap_or_else(|| webhook_status.to_string());

        AlertEvent {
            alert_id,
            alertname,
            cluster_name,
            namespace,
            severity,
            status,
            description,
            summary,
            labels: alert.labels.clone(),
            annotations: alert.annotations.clone(),
            starts_at: alert.starts_at.clone(),
            ends_at: alert.ends_at.clone(),
        }
    }
}

async fn forward_to_mcp_agent(alert_event: &AlertEvent) -> Result<String, String> {
    use spin_sdk::http::{OutgoingRequest, Headers};
    use spin_sdk::http;
    use futures::SinkExt;

    // Serialize the alert event
    let json_body = match serde_json::to_string(alert_event) {
        Ok(json) => json,
        Err(e) => return Err(format!("Failed to serialize alert: {}", e)),
    };

    println!("📤 Forwarding alert {} to MCP agent: {}", alert_event.alert_id, EKS_MCP_AGENT_URL);

    // Create outgoing request
    let headers = Headers::new();
    let _ = headers.set(&String::from("content-type"), &[b"application/json".to_vec()]);

    let req = OutgoingRequest::new(headers);
    req.set_method(&Method::Post).map_err(|e| format!("Failed to set method: {:?}", e))?;
    req.set_path_with_query(Some("/analyze-alert")).map_err(|e| format!("Failed to set path: {:?}", e))?;
    req.set_scheme(Some(&spin_sdk::http::Scheme::Http)).map_err(|e| format!("Failed to set scheme: {:?}", e))?;
    req.set_authority(Some("eks-mcp-alert-agent:8000")).map_err(|e| format!("Failed to set authority: {:?}", e))?;

    // Set body
    let mut body = req.take_body();
    body.send(json_body.into_bytes()).await.map_err(|e| format!("Failed to send body: {:?}", e))?;

    // Send request
    match http::send::<_, spin_sdk::http::IncomingResponse>(req).await {
        Ok(response) => {
            let status = response.status();
            if status >= 200 && status < 300 {
                Ok(format!("Successfully forwarded alert to MCP agent (HTTP {})", status))
            } else {
                let body = response.into_body().await.unwrap_or_default();
                let body_str = String::from_utf8_lossy(&body);
                Err(format!("MCP agent returned HTTP {}: {}", status, body_str))
            }
        }
        Err(e) => Err(format!("Failed to send request to MCP agent: {:?}", e)),
    }
}

#[http_component]
async fn handle_alerts(req: Request) -> anyhow::Result<impl IntoResponse> {
    println!("🚨 Received Alertmanager webhook");

    // Parse the incoming Alertmanager webhook
    let body = req.body();
    let webhook: AlertManagerWebhook = match serde_json::from_slice(body) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("❌ Failed to parse Alertmanager webhook: {:?}", e);
            return Ok(Response::builder()
                .status(400)
                .header("content-type", "application/json")
                .body(r#"{"error": "Invalid JSON payload"}"#)
                .build());
        }
    };

    let webhook_status = webhook.status.as_deref().unwrap_or("unknown");
    println!("📋 Webhook status: {}, alerts: {}", webhook_status, webhook.alerts.len());

    let mut results = Vec::new();
    let mut success_count = 0;
    let mut error_count = 0;

    // Process each alert in the webhook
    for (i, alert) in webhook.alerts.iter().enumerate() {
        let alert_event = AlertEvent::from_alertmanager_alert(alert, webhook_status);

        println!("🔄 Processing alert {}/{}: {} ({})",
                 i + 1,
                 webhook.alerts.len(),
                 alert_event.alertname,
                 alert_event.alert_id);

        // Forward to MCP agent
        match forward_to_mcp_agent(&alert_event).await {
            Ok(success_msg) => {
                println!("✅ {}", success_msg);
                success_count += 1;
                results.push(serde_json::json!({
                    "alert_id": alert_event.alert_id,
                    "alertname": alert_event.alertname,
                    "status": "forwarded",
                    "message": success_msg
                }));
            }
            Err(error_msg) => {
                eprintln!("❌ Failed to forward alert {}: {}", alert_event.alert_id, error_msg);
                error_count += 1;
                results.push(serde_json::json!({
                    "alert_id": alert_event.alert_id,
                    "alertname": alert_event.alertname,
                    "status": "error",
                    "error": error_msg
                }));
            }
        }
    }

    // Build response
    let response_body = serde_json::json!({
        "status": "processed",
        "webhook_status": webhook_status,
        "total_alerts": webhook.alerts.len(),
        "successful_forwards": success_count,
        "failed_forwards": error_count,
        "results": results,
        "timestamp": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    });

    let status_code = if error_count == 0 { 200 } else if success_count > 0 { 207 } else { 500 };

    println!("📊 Processing complete: {}/{} alerts forwarded successfully",
             success_count, webhook.alerts.len());

    Ok(Response::builder()
        .status(status_code)
        .header("content-type", "application/json")
        .body(response_body.to_string())
        .build())
}
