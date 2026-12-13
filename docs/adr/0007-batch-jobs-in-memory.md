# ADR-0007: Batch jobs kept in memory, webhooks only to allowed hosts

> Tiếng Việt: [../vi/adr/0007-batch-jobs-in-memory.md](../vi/adr/0007-batch-jobs-in-memory.md)

- Status: Accepted
- Date: 2026-12-13

## Context
`docs/07-api.md` planned `POST /v1/jobs`: one template, many data items, results fetched later or announced by a webhook. Questions to settle: where jobs and results live, how a job shares the server with synchronous renders, and how to call a URL the client chose without letting the server be used to reach internal hosts (SSRF).

## Decision
1. **In memory, one process.** A job, its compiled template and its results live in the server process until they expire (`BLOOMCAST_JOB_TTL_SECS` after the job finishes). A restart loses them; clients that need durability resubmit. Limits: items per job (`BLOOMCAST_JOB_MAX_ITEMS`) and jobs kept at once (`BLOOMCAST_JOB_MAX`, 429 beyond). No queue service, no database.
2. **Compile once, check before accepting.** The template is loaded and compiled while the request is answered, so template errors, a bad engine or a bad webhook come back as 4xx/422 at once; `202` means only data or conversion can still fail, item by item.
3. **Same render permits.** Items run one after another inside a job and take the same render permits as `/v1/render`, so a batch cannot starve synchronous requests of more than its share. Each item has the request time limit.
4. **Results:** `GET /v1/jobs/{id}` (status per item), `/items/{n}` (one file), `/result` (a ZIP of the files that succeeded plus `job.json`), `DELETE` (cancel or forget).
5. **Webhooks** post the final job status as JSON. They are off until `BLOOMCAST_WEBHOOK_HOSTS` lists the hosts allowed (`*` for any); redirects are not followed; `BLOOMCAST_WEBHOOK_SECRET` adds `X-Bloomcast-Signature: sha256=<HMAC-SHA256 of the body>`. Up to three attempts.
6. Job ids are 128 bits from a keyed hash (std's randomly keyed SipHash): with the API key off, an id is the only thing guarding a job's files.

## Consequences
- Simple to run (one binary, no Redis), but one instance only: behind a load balancer, jobs need sticky routing, and memory bounds the batch size (results of a job of `BLOOMCAST_JOB_MAX_ITEMS` PDFs must fit in RAM).
- A durable or shared store (disk, S3, Redis) can come later behind the same routes, in a new ADR.
