## What and why

<!-- What changes, and why. Link the issue if there is one. -->

## How it was tested

<!-- Tests added or run, and what `just check` printed. -->

## CASA (ADA CASA v2.1.1) review

<!--
For each requirement the change touches, give pass, gap or n/a with
file:line evidence. Fix every gap, or say why it stays open and where it is
tracked. "No security-relevant change" is a valid answer when it is true.
-->

| Requirement | Result | Evidence |
| --- | --- | --- |
|  |  |  |

## Checklist

- [ ] `just check` passes locally.
- [ ] `just scan` passes locally, or CI's Security result is green.
- [ ] No secret, token, cookie or OAuth code in the code, the logs or this description.
- [ ] Per-user data is filtered by owner; another user's row is "not found".
- [ ] Any new exception (in `.config/deny.toml`, `.config/trivyignore.yaml`,
      `.config/zap-rules.tsv` or the `scan_sast` recipe) carries its reason.
