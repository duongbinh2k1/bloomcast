# ADR-0002: Apache-2.0 license, no open-core

> Tiếng Việt: [../vi/adr/0002-license-apache.md](../vi/adr/0002-license-apache.md)

- Status: Accepted
- Date: 2026-12-12

## Context
The main competitors use open-core or custom licenses that forbid SaaS. This is the users' biggest frustration and the reason this project exists.

## Decision
The whole engine, bindings, server and converters are open under Apache-2.0. No features behind a paywall. No restrictions on running it as a service.

## Consequences
- A clear positioning advantage.
- Financial sustainability must come from sponsorship, support/customization services, or a hosted cloud edition — not from closed features.
- Plugins for commercial backends (Aspose…) are adapters only and do not bundle commercial software.
