# Security Policy

## What counts as a security problem in suspect

- A false "bound" or false "always" in `suspect map` (the tool tells an auditor an account check is enforced on every path when it is not).
- A way to drop or weaken a check that bypasses `suspect diff --fail-on loss`.
- A path or git-metadata traversal that lets `suspect-mcp` read outside `SUSPECT_MCP_ROOT`.
- A crash, panic, unbounded memory use or hang on hostile or malformed source input.

## What does not count

- Vulnerabilities in third-party Anchor programs analysed by `suspect`. Report those to the program maintainers, not here.
- Things no offline source reader can see (deployed state, upgrade authority, live oracles, off-chain clients).
- Experimental frontends or frozen hypothesis generators.

## Reporting a vulnerability

Report security issues privately using GitHub Private Vulnerability Reporting on `KhomDev/suspect` (Security tab -> Advisories -> Report a vulnerability).
Include a minimal reproduction (source snippet, command and observed output). Do not open a public issue for an unpatched bypass or traversal.

No response time is guaranteed; reports are handled on a best-effort basis by the sole maintainer.

## Supported versions

| Version | Supported |
|---|---|
| `1.0.x` | yes |
| `1.0.0-rc.*` and `0.x` | no |
