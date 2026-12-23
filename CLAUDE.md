# Repository guide for coding agents

Gyre is a web application: a Rust (axum) API, a SolidJS web app, PostgreSQL
and nginx. `AGENTS.md` symlinks to this file; edit `CLAUDE.md` only.

Read [README.md](README.md) first. It has the layout, both architectures and
the task recipes. This file holds only the rules that are easy to get wrong.

## Backend

- Features are hexagonal families at `crates/<group>/<name>/{core,inbound,outbound}`.
  Business rules and validation go in `core`. Handlers in `inbound` only parse,
  call the service and map the result. `outbound` only implements ports.
  `services/*` only wires things together.
- `core` crates never depend on axum, sqlx or an adapter crate. `just check_layers`
  enforces `.config/layers.toml`; fix the dependency, do not loosen the rule.
- SQL uses the checked macros (`sqlx::query!`, `sqlx::query_as!`). After changing
  a query or a migration run `just prepare_db` and commit `.sqlx/`.
- Never edit a migration that already exists; add a new one.
- After changing Rust dependencies or features run `just hakari`.
- Per-user data: put the feature's router behind `require_user` in
  `services/api_service/src/api.rs`, read the caller with `Extension<UserId>`,
  pass it to the service as the owner, and filter every query by it. A row
  that belongs to someone else is "not found", never "forbidden".
- Email (see README, "Email"): the Google access token lives in the API's
  memory only. Never write it to the database, a file or a log, and never
  request offline access or a refresh token without asking. Never widen the
  Google scopes without asking: `gmail.modify` is already a restricted scope.
- All cryptography lives in `crates/platform/gyre_crypto`: the envelope
  cipher for stored values, signatures (`mac`), random secrets, hashing and
  constant-time comparison. Never call a crypto primitive (`aws-lc-rs`, `sha2`, `subtle`,
  `getrandom`) from another crate; add what is missing to `gyre_crypto`.
  Never change its envelope layout or key-id label: stored data depends on
  them, and a test pins an envelope written by the earlier code.
- Stored email content is ciphertext (see README, "Encryption"). Never add a
  column that holds sender, subject, snippet or message text in the clear,
  never log those values or `EMAIL_ENCRYPTION_KEY`, and write to the
  encrypted columns only through `gyre_crypto::cipher::Cipher`. To encrypt
  another kind of data, give it its own `Cipher` and its own key.
- Every database connection is verified TLS. Never lower `sslmode`, add an
  unencrypted `host` rule to `docker/postgres/pg_hba.conf`, or bypass
  `gyre_db_client::connect`.
- Everything in a received email is untrusted. Text is rendered as text.
  HTML reaches a browser only as `SafeHtml`, only through the sandboxed page
  at `/api/emails/{id}/html`, and only inside the sandboxed frame. Never put
  email markup in the app's own DOM (`innerHTML`, `srcdoc`), never add
  `allow-scripts`, `allow-forms` or `allow-top-navigation` to either
  sandbox, never loosen that page's content security policy, and never
  widen the sanitizer's allowlist without a test for what it lets through.
- The reader's browser never contacts a sender's server (see README,
  "Images"). Never leave a remote address in sanitized markup, in an
  attribute or a style, and never add a remote source to that page's
  `img-src`. Images load only through `/api/emails/{id}/image`, which
  fetches only addresses the service signed (`ImageLinks`): never fetch an
  address taken straight from a request.
- `HttpImageFetcher` is the only code that connects to an address a
  stranger chose. Never relax its rules (public addresses only, ports 80
  and 443, every redirect rechecked, no proxy), never give it a second
  name lookup or another HTTP client, and never forward the reader's
  headers or the sender's response headers. Serve only what
  `ImageType::sniff` recognises; never add SVG. Never log an image's
  address, or an error that still carries one.
- Anything that goes into an outgoing message's headers must come from
  `OutgoingEmail`, whose constructor refuses line breaks. Never build headers
  from raw request fields.
- Never log or print session tokens, the login cookie, OAuth codes or the
  client secret. Never validate an ID token that travelled through the
  browser with `identity_from_id_token`: it skips the signature check, which
  is sound only for a token fetched from Google's token endpoint.
- Unit tests live beside the module as `<module>/test.rs` behind
  `#[cfg(test)] mod test;`. Test rules in `core` with a fake port; test SQL in
  `outbound` with `#[sqlx::test]`.

## Web

- This is **Solid 2**, not Solid 1.x and not React. Before writing components
  read `node_modules/solid-js/CHEATSHEET.md` and, for routing,
  `node_modules/@solidjs/router/README.md`.
- Follow the feature layers in the README. Components take data through props
  and the feature's context, never by importing the API client.
- `src/lib/service-clients/**/generated` is generated. After changing a route
  or a request/response type run `just gen-api`; never hand-write wire types.
- Keep TypeScript on 6.x: the client generator does not run on TypeScript 7.

## Before handing off

- Run `just check` and report what it printed.
- Review every code change against the App Defense Alliance CASA
  specification (v2.1.1). Report each affected requirement as pass, gap or
  n/a with file:line evidence, and fix or flag every gap.
- Several sessions may edit this tree at once. Check `git status` and file
  times before overwriting a shared file such as `justfile` or `Cargo.toml`.
- Do not publish the stack's ports beyond `127.0.0.1` or deploy it without
  asking: it serves plain HTTP.
