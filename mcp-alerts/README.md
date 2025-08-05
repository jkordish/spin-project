# MCP Alerts Component

• Alertmanager supports webhook_configs as a receiver type.
• It will POST JSON payloads describing the alert(s) to any HTTP endpoint you specify.
• As long as your mcp-alert Spin service is reachable inside the cluster (e.g., via a Kubernetes Service and possibly Ingress or just ClusterIP), you can use it as a drop-in receiver.

Alertmanager Config Example

In your alertmanager.yml:

```yaml
receivers:
  - name: "mcp-alerts"
    webhook_configs:
      - url: "http://mcp-alerts.monitoring.svc.cluster.local/alerts"
        send_resolved: true
```

• Here, mcp-alert.monitoring.svc.cluster.local should be the Service name and namespace for your Spin app.
• /alerts should match the route your Spin component exposes.


## Steps to Hook Up Internally

1. Deploy Spin (mcp-alert) as a Service
• kubectl expose deployment mcp-alert --port=80 --name=mcp-alert -n monitoring
• Or define a Service YAML to expose it
2. (Optional) Add an Ingress if needed
• For cluster-external access, but not needed if Alertmanager runs in-cluster.
3. Update Alertmanager webhook_configs
• As shown above—point at your internal Service DNS.
4. Handle the POST in Rust
• Your handler will receive a JSON payload matching the Alertmanager webhook schema.
• Deserialize the JSON and do whatever processing/forwarding you want.

## Example JSON Payload

The Alertmanager will send HTTP POST requests in the following JSON format to the configured endpoint:

```json
{
  "version": "4",
  "groupKey": <string>,              // key identifying the group of alerts (e.g. to deduplicate)
  "truncatedAlerts": <int>,          // how many alerts have been truncated due to "max_alerts"
  "status": "<resolved|firing>",
  "receiver": <string>,
  "groupLabels": <object>,
  "commonLabels": <object>,
  "commonAnnotations": <object>,
  "externalURL": <string>,           // backlink to the Alertmanager.
  "alerts": [
    {
      "status": "<resolved|firing>",
      "labels": <object>,
      "annotations": <object>,
      "startsAt": "<rfc3339>",
      "endsAt": "<rfc3339>",
      "generatorURL": <string>,      // identifies the entity that caused the alert
      "fingerprint": <string>        // fingerprint to identify the alert
    },
    ...
  ]
}
```

## Key Considerations

• No need for public ingress: As long as Alertmanager and your Spin Service are in the same cluster/namespace, internal DNS works fine.
• Auth: By default, this is unauthenticated. You could restrict via NetworkPolicy or add a shared secret/header if you want.
• Scale: If your handler is fast, Spin is very low overhead.