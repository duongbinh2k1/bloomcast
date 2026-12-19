# Security policy

## Reporting a vulnerability

Report vulnerabilities privately through
[GitHub security advisories](https://github.com/duongbinh2k1/bloomcast/security/advisories/new).
Do not open a public issue or pull request.

Please include the commit or version, what an attacker can do, and a
template or request that reproduces it (made-up data only). We aim to
acknowledge a report within three working days and to agree on a
disclosure date with you once a fix is ready.

## Supported versions

Bloomcast is pre-1.0. Security fixes go into the latest release only.

## Scope

Templates and data are untrusted input, so these are particularly in scope:

- a template or package that crashes, hangs or exhausts memory despite the
  safety limits (zip bombs, entry counts, compression ratio, nesting depth,
  iteration limits);
- reading or writing files outside what the caller allowed (zip slip, the
  CLI's `--image-dir` and `--partials`, the server's template store);
- XML external entities or any DTD processing;
- a template causing code execution, network access or a call the host did
  not register;
- server issues: bypassing the API key, reaching another client's job or
  template, a webhook reaching a host or port outside
  `BLOOMCAST_WEBHOOK_HOSTS` or an internal address behind an allowed host
  name, forging `X-Bloomcast-Signature`.

The limits and how they are enforced are in
[Design](docs/en/DESIGN.md#safety-limits-templates-are-untrusted-input).
The package reader, tag parser, normalizer, rich text reader, spreadsheet
renderer and metafile converter are fuzzed.

## Known limitations

These are documented, so they are not vulnerabilities on their own; a way
around the stated mitigation is.

- **No API key by default.** The server is open unless `BLOOMCAST_API_KEY`
  is set (it logs a warning). Without a key, a job id (128 random bits) is
  the only thing guarding a job's files. A template store
  (`BLOOMCAST_TEMPLATE_DIR`) without a key needs
  `BLOOMCAST_ALLOW_ANONYMOUS=1`.
- **Webhooks to `*`.** Setting `BLOOMCAST_WEBHOOK_HOSTS=*` lets clients
  make the server call internal hosts. List the allowed hosts instead.
- **Gotenberg** runs LibreOffice on the rendered document. Keep it on a
  private network, as `docker/compose.yaml` does.
