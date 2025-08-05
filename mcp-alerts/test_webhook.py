#!/usr/bin/env python3
"""
Test script for the Spin Alertmanager webhook
"""
import asyncio
import httpx
import json
from datetime import datetime

# Test configurations
WEBHOOK_URL = "http://localhost:3000"  # Adjust for your Spin app URL

async def test_alertmanager_webhook():
    """Test with a realistic Alertmanager webhook payload"""
    print("🧪 Testing Alertmanager webhook transformation...")
    
    # Realistic Alertmanager webhook payload
    alertmanager_payload = {
        "receiver": "eks-mcp-webhook",
        "status": "firing",
        "alerts": [
            {
                "status": "firing",
                "labels": {
                    "alertname": "PodCrashLooping",
                    "cluster": "production-eks",
                    "namespace": "monitoring",
                    "pod": "prometheus-server-0",
                    "container": "prometheus",
                    "severity": "critical",
                    "job": "kubernetes-pods"
                },
                "annotations": {
                    "description": "Pod monitoring/prometheus-server-0 is crash looping",
                    "summary": "Pod is in CrashLoopBackOff state for 5+ minutes",
                    "runbook_url": "https://runbooks.example.com/pod-crash-loop"
                },
                "startsAt": "2024-01-15T10:30:00.000Z",
                "generatorURL": "http://prometheus:9090/graph",
                "fingerprint": "abc123def456"
            },
            {
                "status": "firing",
                "labels": {
                    "alertname": "HighCPUUsage",
                    "cluster": "production-eks",
                    "namespace": "default",
                    "pod": "nginx-deployment-xyz",
                    "container": "nginx",
                    "severity": "warning"
                },
                "annotations": {
                    "description": "CPU usage is above 80% for 10 minutes",
                    "summary": "High CPU usage detected"
                },
                "startsAt": "2024-01-15T10:25:00.000Z",
                "generatorURL": "http://prometheus:9090/graph",
                "fingerprint": "def456ghi789"
            }
        ],
        "groupLabels": {
            "cluster": "production-eks"
        },
        "commonLabels": {
            "cluster": "production-eks"
        },
        "commonAnnotations": {},
        "externalURL": "http://alertmanager:9093",
        "version": "4",
        "groupKey": "{}:{cluster=\"production-eks\"}",
        "truncatedAlerts": 0
    }
    
    async with httpx.AsyncClient(timeout=30.0) as client:
        try:
            print(f"📤 Sending webhook to: {WEBHOOK_URL}")
            print(f"📋 Payload contains {len(alertmanager_payload['alerts'])} alerts")
            
            response = await client.post(
                WEBHOOK_URL,
                json=alertmanager_payload,
                headers={"Content-Type": "application/json"}
            )
            
            print(f"📊 Response Status: {response.status_code}")
            
            if response.headers.get("content-type", "").startswith("application/json"):
                result = response.json()
                print("📄 Response:")
                print(json.dumps(result, indent=2))
                
                # Analyze results
                if "results" in result:
                    for alert_result in result["results"]:
                        status = alert_result.get("status", "unknown")
                        alertname = alert_result.get("alertname", "unknown")
                        if status == "forwarded":
                            print(f"   ✅ {alertname}: Successfully forwarded")
                        else:
                            print(f"   ❌ {alertname}: {alert_result.get('error', 'Unknown error')}")
            else:
                print(f"📄 Response Body: {response.text}")
                
        except Exception as e:
            print(f"❌ Webhook test failed: {e}")

async def test_health_check():
    """Test a simple GET request to see if the webhook is running"""
    print("\n🏥 Testing webhook health...")
    
    async with httpx.AsyncClient(timeout=10.0) as client:
        try:
            response = await client.get(WEBHOOK_URL)
            print(f"Health Status: {response.status_code}")
            print(f"Response: {response.text}")
        except Exception as e:
            print(f"❌ Health check failed: {e}")

async def main():
    """Run all tests"""
    print("🚀 Starting Spin Alertmanager Webhook Tests\n")
    
    await test_health_check()
    await test_alertmanager_webhook()
    
    print("\n✅ Tests completed!")

if __name__ == "__main__":
    asyncio.run(main())