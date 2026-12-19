# Cross-agent resume demo

Complete the [quickstart](../QUICKSTART.md), connect your clients and restart them.
Open `demo/sample-app` as the working directory.

In Claude Code:

> Use Blob to review this app's authentication. Save auth-findings.md in
> projects/sample-app and checkpoint auth-review with the saved artifact version.
> Leave authorization and the final report for the next session.

In Codex or another connected agent:

> Use Blob to resume auth-review. Read the saved versions, review authorization,
> save final-report.md, and checkpoint as done using the last checkpoint version as if_version.

Inspect the result:

```sh
blob ckpt show auth-review
blob ls projects/sample-app
blob log projects/sample-app/auth-findings.md
```

Checkpoint history identifies both authors. Saved artifact revisions stay pinned;
resume reports unavailable versions instead of substituting newer content.

`demo/run-e2e.sh` runs an automated MCP handoff and recovery check without model API calls.
