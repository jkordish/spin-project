# spin-project
playing around with spin/wasm/rust

Mostly rough notes. May work for you.

# Deploying the Spin App to Kubernetes with Spin Operator (SpinKube)

This guide shows you how to deploy your Spin (WASM) app to a Kubernetes cluster using the official [Spin Operator (SpinKube)](https://github.com/spinkube/spin-operator).
This approach makes your WASM app first-class in K8s: you get scaling, service exposure, and native configuration.

---

## 1. Prerequisites

- Access to a Kubernetes cluster (EKS, k3d, Kind, etc.)
- `kubectl` installed and configured
- `spin` CLI installed (`brew install fermyon/tap/spin` or see [Spin Docs](https://developer.fermyon.com/spin/))
- Docker and access to an OCI image registry (like GitHub Container Registry, DockerHub, etc.)

> **Note:** Installing SpinKube operator and CRDs alone is *not* enough—SpinApps will not run unless the shim is installed on each node via KWasm or manual install.

---

## 2. Install the Spin Operator and Runtime

Add RuntimeClass and CRDs

```bash
kubectl apply -f https://github.com/spinframework/spin-operator/releases/download/v0.6.1/spin-operator.runtime-class.yaml
kubectl apply -f https://github.com/spinframework/spin-operator/releases/download/v0.6.1/spin-operator.crds.yaml
```

Install spin-operator via Helm:

```bash
helm install spin-operator \
  --namespace spin-operator \
  --create-namespace \
  --version 0.6.1 \
  --wait \
  oci://ghcr.io/spinframework/charts/spin-operator
```

```bash
kubectl -n spin-operator set resources deployment spin-operator-controller-manager \
  --requests=memory=256Mi,cpu=100m \
  --limits=memory=512Mi,cpu=500m
```

Install shim executor

```bash
kubectl apply -f https://github.com/spinframework/spin-operator/releases/download/v0.6.1/spin-operator.shim-executor.yaml
```

Verify pods and CRDs are present:

```bash
kubectl get pods -n spin-operator-system
kubectl get crds | grep spin
```

Create a SpinAppExecutor in your target namespace (e.g., `monitoring`):

```yaml
apiVersion: core.spinkube.dev/v1alpha1
kind: SpinAppExecutor
metadata:
  name: containerd-shim-spin
  namespace: monitoring
spec:
  createDeployment: true
  deploymentConfig:
    installDefaultCACerts: true
    runtimeClassName: wasmtime-spin-v2
    otel:
      exporter_otlp_traces_endpoint: "http://tempo.monitoring.svc.cluster.local:4318/v1/traces"
```

Add spin RuntimeClass:

```yaml
apiVersion: node.k8s.io/v1
kind: RuntimeClass
metadata:
  name: spin
handler: spin
```

Add label to Karpenter Nodepool (if using Karpenter):

```yaml
  template:
    metadata:
      labels:
        node.kubernetes.io/runtimeclass: spin
```

---

### 2b. Install the Spin Shim Runtime on Nodes (KWasm Operator for EKS)

**Registering the Spin executor does NOT install the actual runtime!**
You MUST install the Spin containerd shim on every node that will run SpinApps.

```bash
helm repo add kwasm http://kwasm.sh/kwasm-operator/
helm install \
  kwasm-operator kwasm/kwasm-operator \
  --namespace kwasm \
  --create-namespace \
  --set kwasmOperator.installerImage=ghcr.io/spinframework/containerd-shim-spin/node-installer:v0.19.0
```

**Mark the nodes to receive the shim:**

```sh
kubectl annotate node -l xdr.svc/pool=monitoring kwasm.sh/kwasm-node=true
```

Or use a Job to annotate all current and future nodes in the monitoring pool (recommended):
Manifest file called annotate-kwasm-nodes.yaml

```yaml
apiVersion: v1
kind: ServiceAccount
metadata:
  name: kwasm-node-annotator
  namespace: monitoring

---
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRole
metadata:
  name: kwasm-node-annotator
rules:
  - apiGroups: [""]
    resources: ["nodes"]
    verbs: ["get", "list", "patch"]

---
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRoleBinding
metadata:
  name: kwasm-node-annotator
roleRef:
  apiGroup: rbac.authorization.k8s.io
  kind: ClusterRole
  name: kwasm-node-annotator
subjects:
  - kind: ServiceAccount
    name: kwasm-node-annotator
    namespace: monitoring

---
apiVersion: batch/v1
kind: Job
metadata:
  name: annotate-kwasm-nodes
  namespace: monitoring
spec:
  template:
    spec:
      serviceAccountName: kwasm-node-annotator
      containers:
        - name: annotate
          image: bitnami/kubectl:latest
          command:
            - /bin/sh
            - -c
            - |
              kubectl annotate node -l xdr.svc/pool=monitoring kwasm.sh/kwasm-node=true --overwrite
          env:
            - name: KUBECONFIG
              value: /opt/bitnami/kubectl/.kube/config
      restartPolicy: OnFailure
```

```sh
kubectl apply -f annotate-kwasm-nodes.yaml
```

- This will install the Spin runtime (shim) onto all monitoring pool nodes via the operator.

**Verify install:**

```sh
kubectl get pods -n kwasm
kubectl logs -n kwasm <kwasm-operator-pod>
```

---

## 3. Build and Publish Your Spin App

### Build the WASM app:
```sh
kubectl get pods -n kwasm
kubectl logs -n kwasm <kwasm-operator-pod>
```

---

## 3. Build and Publish Your Spin App

### Build the WASM app:

```sh
spin build
```

### Log in to your registry (ECR example):

```sh
aws ecr get-login-password --region us-west-2 \
  | spin registry login <aws_account_id>.dkr.ecr.us-west-2.amazonaws.com --username AWS --password-stdin
```

```sh
spin registry push your-repo/mcp-gateway
```

---

## 4. Deploy with a SpinApp Manifest

Create a `spinapp.yaml` (example below).
**Make sure the image matches what you pushed.**

```yaml
apiVersion: core.spinkube.dev/v1alpha1
kind: SpinApp
metadata:
  name: mcp-gateway
  namespace: monitoring
spec:
  image: yourrepo/mcp-gateway
  replicas: 1
```

Apply it:

```bash
kubectl apply -f spinapp.yaml
```

---

## 5. Expose via Kubernetes Ingress

Example Ingress (for nginx-internal):

```yaml
apiVersion: networking.k8s.io/v1
kind: Ingress
metadata:
  name: mcp-gateway
spec:
  ingressClassName: nginx-internal
  rules:
    - host: mcp-gateway.YOURDOMAIN.com
      http:
        paths:
          - path: /
            pathType: Prefix
            backend:
              service:
                name: mcp-gateway
                port:
                  number: 80
```

---

## 6. Debug & Manage

- Check Spin app status:
  `kubectl get spinapps`
- Logs:
  `kubectl logs deployment/mcp-gateway`
- Update image or config:
  Update the manifest and re-apply

---

## 7. References

- [SpinKube / Spin Operator GitHub](https://github.com/spinkube/spin-operator)
- [Spin Documentation](https://developer.fermyon.com/spin/)
- [Spin Registry Tutorial](https://spinframework.dev/v3/registry-tutorial)
- [WASM on Kubernetes](https://wasmlabs.dev/)

---

## Troubleshooting

- **No endpoints/pods appear for your SpinApp?**
  - Make sure the shim is installed on at least one node in your pool with `kwasm.sh/kwasm-node=true` and the correct labels.
- **Pods stuck Pending?**
  - Check for RuntimeClass or executor mismatches, and verify your node labels and shim install.
- **Still not working?**
  - Re-run all the above steps, and check [SpinKube issues](https://github.com/spinkube/spin-operator/issues) for breaking changes in the latest release.