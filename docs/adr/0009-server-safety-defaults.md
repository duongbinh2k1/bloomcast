# 0009 — Server safety defaults: webhook addresses, job memory, random ids, no anonymous store

- Status: Accepted
- Date: 2026-12-19

## Context
A review of the server (December 2026) found that ADR 0006's protections relied on things that do not hold on their own. A host allowed for webhooks could resolve to an internal address, or be pointed there later (DNS rebinding), and any port was accepted. Jobs were limited by count while their results, held in memory, were not. Job ids came from std's SipHash with guessable inputs, though ADR 0006 counts on the id alone to guard a job's files when the API key is off. A server with a template folder and no API key let anyone delete or fill the stored templates.

## Decision
This replaces points 5 and 6 of ADR 0006; the rest of it stands.
1. **Webhook destinations.** `BLOOMCAST_WEBHOOK_HOSTS` entries are `host`, `host:port`, an IP literal or `*`; an entry without a port allows the scheme's default port only. Before each attempt a host name is resolved, and the webhook is refused for good if any address is loopback, private, shared (100.64/10), link-local, unique-local, unspecified, broadcast or multicast (IPv4 inside IPv6 judged as IPv4). The request goes to the addresses just checked, through a client with no proxy and no redirects. An IP literal listed, or `*`, skips the address check: that is how an operator allows an internal receiver.
2. **Job memory.** `BLOOMCAST_JOB_MAX_BYTES` (default 1 GiB) bounds the results held: a new job is refused with `429 JOBS_MEMORY_FULL` once the store is full, and an item whose result would go past the bound fails with that code while the job goes on.
3. **Job ids** are 128 bits from the operating system's random source.
4. **No anonymous template store.** With `BLOOMCAST_TEMPLATE_DIR` set and no `BLOOMCAST_API_KEY`, the server refuses to start unless `BLOOMCAST_ALLOW_ANONYMOUS=1`. `docker/compose.yaml` sets that flag for local use and listens on `127.0.0.1` only.

## Consequences
- A deployment running a template folder without a key must set a key or the flag; this is a breaking change for it, named in the changelog.
- Webhooks to an internal service must list its IP address, not its name.
- Results past 1 GiB in memory need the bound raised; a shared store, as ADR 0006 foresees, remains the way to hold more.
