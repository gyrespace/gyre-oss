# Gyre

A web application: a Rust ([axum](https://github.com/tokio-rs/axum)) API, a
[SolidJS](https://www.solidjs.com) single-page app, PostgreSQL, and nginx in
front, all runnable with Docker.

It ships **sign-in with Google**, an **inbox** on the home page that shows
mail imported from the person's Gmail, with pages to **open a message** and
**compose and send** one, and **notes** (list, create, delete). Each person
sees only their own mail and notes. Every feature is built through every
layer; use them as the pattern for the next one.

## Quick start

You need Docker, [just](https://github.com/casey/just), Rust (stable, 1.94 or
newer) and Node.js (22.12 or newer).

```sh
just setup        # create .env and the local TLS certificates, install JavaScript dependencies
```

`just setup` generates a database password, an email encryption key and a
development CA with a certificate for the local Postgres. None of them leave
your machine or enter git.

Sign-in needs a Google OAuth client, so create one before the first run:

1. In the [Google Cloud console](https://console.cloud.google.com/apis/credentials),
   create an OAuth client of type **Web application**.
2. Add these **authorized redirect URIs** to it:
   `http://localhost:3000/oauth/callback` (Docker stack) and
   `http://localhost:5173/oauth/callback` (host development).
3. Put its id and secret in `.env` as `GOOGLE_CLIENT_ID` and
   `GOOGLE_CLIENT_SECRET`.
4. For mail, in the same Google Cloud project: enable the **Gmail API**
   (APIs & Services > Library), and add the scope
   `https://www.googleapis.com/auth/gmail.modify` on the OAuth consent screen
   (Data access). While the app is in *Testing*, add each person who will
   sign in as a **test user**.

```sh
just docker_up    # build and start Postgres, the API and nginx
```

Open <http://localhost:3000> and continue with Google. `just docker_down` stops the stack and keeps the
data.

For day-to-day development, run the pieces on the host instead so edits reload:

```sh
just run          # terminal 1: Postgres in Docker, API on localhost:8080
just web          # terminal 2: Vite dev server on localhost:5173
```

The dev server proxies `/api` and `/oauth/callback` to the API, exactly as
nginx does in Docker, so the browser only ever talks to one origin. Open the
app at the address in `PUBLIC_URL` (`http://localhost:5173` by default): that
is where Google sends the browser back to.

`just` on its own lists every recipe. `just check` runs everything CI should:
linters, the layer check, and the Rust and web tests.

## Layout

| Path | Contents |
| --- | --- |
| `apps/web/` | The SolidJS app (Solid 2, Vite, Tailwind). |
| `services/` | Deployable binaries. Each is a composition root: it wires adapters into services and serves them. `api_service` is the HTTP API. |
| `crates/` | Reusable backend libraries, grouped by feature: `crates/<group>/<name>`. |
| `crates/notes/notes/{core,inbound,outbound}` | The notes feature as a hexagonal family (see below). |
| `crates/accounts/auth/{core,inbound,outbound}` | Sign-in with Google and sessions, as another family. |
| `crates/email/emails/{core,inbound,outbound}` | The Gmail import, its folders, and the emails it stores. |
| `crates/gyre_db/gyre_db_client/` | The database: `migrations/` and the connection pool. |
| `crates/platform/` | Plumbing every service shares (logging, shutdown, the clock), `gyre_crypto` (all cryptography: encryption of stored values, signatures, random tokens, hashing) and the generated `workspace_hack` crate. |
| `crates/types/` | Leaf value types shared across crates: the JSON error body, `UserId`. |
| `docker/` | Dockerfiles, Compose files, the nginx config, and the local Postgres's TLS setup. |
| `checks/`, `.config/layers.toml` | The crate layering rules and the script that enforces them. |
| `.sqlx/` | SQLx's query cache, so the workspace compiles without a database. |

## Backend architecture

Backend features are **hexagonal**: the domain sits in the middle and knows
nothing about HTTP or SQL. Dependencies only point inward.

```text
inbound adapters ──► core (models, ports, services) ◄── outbound adapters
services/* (composition roots) ──► all three
```

For notes:

- **`notes_core`** holds the models (`Note`, `NewNote`, `NoteError`), the ports
  (`NoteService`, which adapters call, and `NoteRepository`, which the service
  needs), and `NoteServiceImpl`. Validation and every business rule live here.
  It may not depend on axum, sqlx or either adapter.
- **`notes_inbound`** is the axum router. Handlers parse the request, call the
  service, and turn the result or `NoteError` into an HTTP response. No rules,
  no SQL.
- **`notes_outbound`** implements `NoteRepository` with SQLx. It reports facts
  and leaves decisions to the service.
- **`api_service`** builds the pool, hands the repository to the service and
  the service to the router, then serves it. No business logic.

`just check_layers` fails the build when a crate breaks these rules, for
example if a `core` crate gains a dependency on `sqlx`.

The API is mounted at `/` and again under `/api`. nginx forwards `/api/*`
unchanged, and the container healthcheck probes `/health` directly.

## Sign-in

Sign-in is OpenID Connect's authorization code flow with PKCE. It asks Google
for identity (`openid email profile`) and for access to Gmail
(`gmail.modify`), which the [email features](#email) use:

1. `GET /api/auth/google/login` creates the attempt's secrets (`state`, PKCE
   verifier, `nonce`), stores them in a short-lived cookie on that browser,
   and redirects to Google.
2. Google redirects back to `/oauth/callback`. The API checks the `state`
   against the cookie, redeems the code server to server, validates the ID
   token (issuer, audience, expiry, nonce), and requires a verified email.
3. The API creates or refreshes the account, opens a 7-day session, and sets
   the session cookie. Only the token's SHA-256 is stored.

`GET /api/auth/me` reports who is signed in and `POST /api/auth/logout` ends
the session. Every `/api/notes` route sits behind the `require_user`
middleware, and every notes query filters by owner.

Both cookies are `__Host-` prefixed, `HttpOnly`, `Secure` and `SameSite=Lax`.
Browsers accept `Secure` cookies over plain HTTP only on `localhost`, so
anywhere else the app must be served over HTTPS. Writes that a browser labels
as coming from another site (`Sec-Fetch-Site`) are refused with 403.

### Signing in from an app

Google refuses to sign anyone in inside an app's own window, so Gyre's
desktop and phone apps sign in through the system's browser and take the
result back on a `gyre://` address:

1. The app makes a PKCE verifier and opens
   `GET /api/auth/app/start?challenge=<S256 of it>` in the browser. The API
   keeps the challenge in the login cookie with the attempt's secrets.
2. The sign-in runs as above, with the same checks. At `/oauth/callback`
   the browser gets no session: the API stores the SHA-256 of a one-time
   code with the account and the challenge (`app_sign_ins`) and sends the
   browser to `/desktop/signed-in#code=…`. That page, whose `#…` never
   reaches a server, passes `gyre://signed-in?code=…` to the app.
3. The app sends the code and the verifier to `POST /api/auth/app/token`.
   The code is deleted the first time it is presented; within two minutes
   and with the verifier, it buys a 7-day session, which the app puts in
   its window's session cookie.

Another app that claims `gyre://` gets a code it cannot use without the
verifier. The mailbox access granted while signing in is held for the
person, as in a browser, so the app's session has the mailbox too.

## Email

Signing in is also what connects the person's Gmail: there is no separate
"connect" step and nothing from Google is stored.

**Connecting.** The token exchange at sign-in returns an access token that
Google honours for about an hour. If the person left the Gmail permission
ticked, auth passes it to its `SessionListener`
(`services/api_service/src/mailbox_session.rs`), which hands it to the emails
service. The token is kept **in the API's memory only**
(`emails_outbound::memory`), keyed by user, until it expires, the person
signs out, or the API restarts. It is never written to the database or logs,
and Google issues no refresh token.

**Importing.** Connecting marks the import as running and hands it to the
sync driver (`emails_inbound::sync`), so the sign-in is not delayed. One
background task per person then:

1. Takes the mailbox's position: Gmail's change-log `historyId` and the
   mailbox's size. Changes after that position are "new mail".
2. Copies the **whole mailbox** (every folder, spam and trash included)
   **newest first, 100 messages a page**, so the newest mail is on the home
   page within seconds. Each page saves Gmail's page token in
   `email_imports`; messages already stored are skipped, not fetched again.
3. While the home page is open (it asks for the inbox every four seconds),
   checks Gmail's change log every five seconds and applies what changed:
   new mail, deletions, archiving and read state.

Only list fields are read (`format=metadata`): sender, recipients, subject,
snippet, date and Gmail's labels.

**Folders.** Each email is stored once, with the Gmail system labels it
carries (`INBOX`, `SENT`, `DRAFT`, `STARRED`, `IMPORTANT`, `SPAM`, `TRASH`,
`UNREAD` and the `CATEGORY_*` tabs) and the ids of the labels the person
made (`Label_` and digits). A folder is a filter on those labels
(`emails_core::models::Folder`): Inbox, Starred, Important, Sent, Drafts,
All mail (everything but spam and trash), Spam, Trash, and the Social,
Promotions, Updates and Forums categories. Inbox is **Primary only**, as
in Gmail: inbox mail Gmail sorted into Social, Promotions, Updates or
Forums is shown under that category instead, with no tabs.

**Conversations.** Lists show Gmail's conversations (threads), not single
messages: one line each, summed up by the newest message, with who wrote
its messages, how many there are, and whether any is unread. A conversation
is in a folder or label when any of its messages is, as in Gmail, and its
Spam and Trash messages show only in Spam and Trash. Folder and label
counts count conversations. Opening one (`GET /api/emails/{id}/thread`)
lists its messages from the database, oldest first, with no Gmail call;
the clicked message and any unread ones open, and opening another fetches
its text then. Conversations use the thread id Gmail gives every message,
which the import already stored.

Opening a conversation also marks it as read, as in Gmail. The web app names
the unread messages it shows (`POST /api/emails/read`), so one that arrives
meanwhile stays unread. The API removes Gmail's `UNREAD` label from those that
are the person's own, in one `messages.batchModify` call, and updates the
database only once Gmail has accepted. If Gmail cannot be reached the
conversation still opens and stays unread. The `GET` routes change nothing.

Rows ticked in a list can be marked as read or unread too. A list knows only
each conversation's newest message, so "Read" sends those with
`conversations: true` and the API marks every unread message shown in them;
"Unread" (`POST /api/emails/unread`) marks the newest message, which
makes the conversation unread. A row's star works the same way:
`POST /api/emails/star` stars the newest message, and `POST /api/emails/unstar`
takes the star off every message shown in the conversation. "Delete" (`POST
/api/emails/trash`) moves every message shown in the ticked conversations to
Gmail's Trash, out of the inbox or Spam. Gmail empties Trash after about 30
days; Gyre never deletes mail for good, which `gmail.modify` does not allow,
and offers no Delete in Trash. These are the only labels Gyre ever changes:
`UNREAD`, `STARRED`, `TRASH`, and `INBOX` and `SPAM` when mail goes to Trash.

**Labels.** The labels the person made are listed under the folders, read
only: Gyre never creates, renames, applies or removes one of them. Their names
come from Gmail's `labels.list` when the import takes its position and
whenever mail changes, and are stored encrypted in `email_labels`, since a
label's name can be as telling as a subject. Labels Gmail is told to hide
from its own list are left out. `GET /api/emails/labels` lists them with
their unread counts, and `GET /api/emails?label=Label_12` lists one. This
needs no Gmail scope beyond `gmail.modify`. `GET /api/emails?folder=` lists
one, and `GET /api/emails/folders` gives the count Gmail shows beside each:
unread for most, every draft for Drafts, none for Starred, Sent, All mail and
Trash. Archiving or moving mail in Gmail moves it between folders here at
the next check; only mail deleted for good is removed. Sent mail and drafts
are listed by recipient, which is stored encrypted like the sender. Gmail
allows each user 6,000 quota units a minute by default; Gyre's Cloud project
has it raised to 15,000 ("Units per minute per user" under the Gmail API's
quotas). Reading one message's headers (`format=metadata`) costs 20 units,
and opening one (`full`) 60, so reads are paced to 10 messages a second
(12,000 units a minute), evenly spaced, to leave room for the other calls.
A mailbox of about 5,000 messages takes some 9 minutes; 25,000, about 42.
Refused calls count against the minute too. On a project still at the
default, the first rate limits slow the reads to what it allows. The costs
and limits are on Google's
[quota page](https://developers.google.com/workspace/gmail/api/reference/quota).

When Gmail says the quota is used up anyway (429, or 403 with a rate-limit
reason, as when another app reads the same mailbox through the same Google
Cloud project), the import waits a minute and carries on; it does not count
as a failure. Each limit also halves the read pace, which then creeps back
up a step per page. Paying for Google Cloud does not raise these limits:
the Gmail API has no paid tier. The per-user limit is under **APIs &
Services → Gmail API → Quotas** in the Google Cloud console.

The task ends when the access token expires or is revoked, or when older
mail is all copied and nobody has had the inbox open for 30 seconds. An
import cut off by the token's hour is shown as **paused** with its
progress; the next sign-in resumes it from the saved page. If the change
log is too old for Gmail (about a week) or too long, the copy runs again
from the newest page, skipping stored messages; a message deleted in
Gmail during such a gap stays in the list.

**Opening.** `GET /api/emails/{id}` fetches that message from Gmail with
`format=full` and returns its text and whether it has an HTML version.
Nothing fetched this way is stored, and attachments are not fetched.

A message with an HTML version is shown with its own formatting, the way a
mail client shows it. The sender wrote that markup, so three independent
layers keep it away from the app:

1. **Sanitizing.** `emails_core::html::SafeHtml` keeps structure, basic
   formatting, inline styles, links and images, and removes everything
   else: scripts, event handlers, `<style>` blocks, forms, frames, images
   loaded from a style, and any address that is not `http`, `https` or
   `mailto`.
2. **A document of its own.** `GET /api/emails/{id}/html` serves the result
   as a separate page, which the web app puts in an `<iframe>`. Both the
   response and the frame are sandboxed: no scripts, no form submission, no
   navigating the app.
3. **A content security policy** on that page that allows inline styles and
   nothing else.

Links open in a new tab that is told neither where the click came from nor
how to reach back.

**Images.** An email's images show without asking, and the reader's
browser still never contacts the sender's server. Letting it would give the
sender the reader's network address and browser, and a place to set
cookies. Instead the API fetches each image itself and passes it on:

1. The sanitizer replaces every remote image address with a reference to
   the API: `image?u=<address>&s=<signature>`, relative to the email's
   page, so it resolves to `GET /api/emails/{id}/image`. The page's policy
   allows images from the app and from inside the message, and from nowhere
   else.
2. The signature (HMAC-SHA-256, `gyre_crypto::mac`) covers the address, the
   email and the person. The API fetches only addresses it signed, for the
   person it signed them for; anything else is a 404. Without this the route
   would fetch whatever address a signed-in person typed. The key is made
   at startup and kept in memory, so references end with the process.
3. `emails_outbound::images::HttpImageFetcher` makes the request. The
   address came from a stranger and the request leaves from inside the
   service's network, so it connects only to public internet addresses, on
   ports 80 and 443. A host name is resolved once, every address it
   resolves to must be public, and the connection goes to exactly those
   addresses; redirects are checked the same way, three at most. It sends
   no cookie, no referrer and nothing from the reader's request, uses no
   proxy, gives up after 10 seconds and stops at 5 MiB.
4. What comes back is passed on only if the data itself starts like a PNG,
   JPEG, GIF, WebP or AVIF, whatever the server called it. SVG is refused:
   it can carry scripts. Nothing is stored, and the response is
   `no-store`: the browser does not keep it either, so no email content is
   left on the device. Reopening an email fetches its images again.

An email shows at most 200 remote images. What this does not hide is that
an image was fetched, and when: a sender who puts a different address in
every message can still tell that the message was opened, as with other
mail services that proxy images. nginx's access log records paths without
query strings, because an image's address often names the recipient. Its
error log would write the whole request line beside an error, so the image
route and the sign-in callback log errors only at `emerg`, which nothing
on them reaches: a failed image is left with its path and status in the
access log. The web container's nginx does this; in
production, set up any proxy in front of it the same way.

A message with no HTML version is shown as text, laid out as paragraphs
with quoted lines set apart and web addresses turned into links.

**Sending.** `POST /api/emails/send` takes `to` (comma-separated addresses),
`subject` and `body`, validates them, builds the message and hands it to
Gmail, which sends it from the person's own address. Recipients must be bare
addresses and the subject a single line, which is what keeps a crafted value
from adding headers of its own.

`GET /api/emails?limit=N` returns the newest `N` stored emails (100 by
default, at most 1000), whether there are more (`has_more`), the import's
state (`running`, `paused`, `completed`, `failed`, `access_not_granted`,
`never_run`) with `stored_count` and `inbox_total`, and
`mailbox_connected`. Asking counts as having the inbox open. The home page
asks every four seconds while Gmail is connected or an import is running,
pauses while its tab is hidden, and lists older mail 100 at a time with
**Show older emails**.

Things that follow from this design:

- After about an hour, or an API restart, opening and sending answer 409 and
  the pages offer **Reconnect Gmail**, which is signing in again. The
  imported list stays visible.
- New mail arrives only while Gmail is connected: for about an hour after
  sign-in. Signing in again picks up everything that changed meanwhile.
- A person who unticks the Gmail permission is still signed in; the home page
  explains and offers to grant it.
- An import that makes no progress for five minutes (the service stopped
  mid-import) is shown as paused.
- Five failed steps in a row mark the import as failed; signing in again
  resumes it.
- The token store is per process. With more than one API instance it must be
  replaced by a shared one.

`gmail.modify` is a **restricted** Google scope: it lets the app read, send
and change mail (everything except permanent deletion). It works for test
users while the OAuth app is in Testing; publishing the app to everyone
requires Google's verification, including a security assessment.

To protect another feature's routes, wrap its router in `require_user` in
`services/api_service/src/api.rs` and read the caller with
`Extension<UserId>`. To make a page private in the web app, wrap it in
`RequireUser` from `features/auth`.

## Encryption

**In transit.** Every connection to Postgres is TLS with the server's
certificate verified. The API refuses to start with a `DATABASE_URL` that
does not set `sslmode=verify-full` (or `verify-ca`), on a developer's machine
as much as anywhere else, and the local Postgres rejects any connection that
is not TLS (`docker/postgres/pg_hba.conf`). Locally the certificate comes
from a development CA created by `docker/postgres/dev-certs.sh`; clients
trust it through `sslrootcert`. Calls to Google and Gmail are HTTPS.

**At rest.** The content of stored emails (sender name, sender address,
subject and snippet) is encrypted by the application with AES-256-GCM before
it is written, so the database, its backups and anyone with a SQL console
see only ciphertext. Each value gets a fresh random nonce and is bound to
its owner, message and column: a ciphertext copied to another row or another
person fails to decrypt instead of showing up as their mail.

The cipher is not specific to email. It lives in
`crates/platform/gyre_crypto`, which holds all of the workspace's
cryptography: the envelope cipher (`cipher`), the helpers for random
tokens, hashing and constant-time comparison (`secrets`) that sign-in uses,
and the signatures on image references (`mac`).
To encrypt another kind of data, build another `Cipher` with its own key.

Not encrypted, because the application filters and sorts by them: who owns
an email, Gmail's ids for it, when it arrived, and whether it was unread.
Notes, account names and addresses are not encrypted either. Message text is
never stored at all.

**The key.** `EMAIL_ENCRYPTION_KEY` is 32 random bytes, base64-encoded
(`openssl rand -base64 32`). Keep it out of git and out of the database; in
a deployment, supply it from a secret store. If it is lost, stored email
cannot be read; nothing else is affected, and each person's mail comes back
when they next sign in.

**Rotating the key.** Put the new key in `EMAIL_ENCRYPTION_KEY` and the old
one in `EMAIL_ENCRYPTION_KEY_PREVIOUS`, then restart the API. New mail is
encrypted with the new key and mail stored under the old one stays readable.
New and changed messages are stored under the new key, but messages that
were already stored keep their old encryption: importing skips them. **Do
not remove the previous key** until stored email has been re-encrypted;
there is no tool for that yet. Without it, rows sealed with a removed key
are left out of the list and logged, and come back only if the stored mail
is cleared so the next sign-in imports it afresh.

## Frontend architecture

Each feature under `apps/web/src/features/<feature>/` is layered the same way,
so its logic runs without the app and its views render against a fake:

| Layer | Holds |
| --- | --- |
| `core/` | The feature's types and pure functions. No Solid, no network. |
| `context/` | The contract the feature needs from outside (`NotesSource`) and the context that provides it. |
| `queries/` | The real implementation of that contract: calls the API client and decodes wire data into `core/` types. |
| `primitives/` | Reactive state and actions, with no markup. |
| `components/` | Presentational components driven by props. |
| `views/` | A use case composed from context, primitives and components. |
| `<feature>.tsx` | Production wiring: mounts the view with the real `queries/` implementation. The route points here. |
| `tests/` | Helpers shared by the feature's tests, such as the fake source. |

Routes are declared once in `apps/web/src/routes/router.ts`.

The API client under `apps/web/src/lib/service-clients/api-service/generated/`
is generated from the API's OpenAPI document. Never edit it or hand-write wire
types; run `just gen-api` after changing a route or a request/response type.

## Common tasks

| When you | Run |
| --- | --- |
| Change a route or a request/response type | `just gen-api` |
| Change a SQL query or add a migration | `just prepare_db` (refreshes `.sqlx/`) |
| Add, remove or change a Rust dependency | `just hakari` |
| Want to format everything | `just fmt` |
| Are about to hand work off | `just check`, then `just scan` |

**Add a migration:** create
`crates/gyre_db/gyre_db_client/migrations/<YYYYMMDDHHMMSS>_<name>.sql`. Never
edit a migration that has already run anywhere. The API applies pending
migrations when it starts; `just migrate_db` applies them without starting it.

**Add a backend feature:** copy the `crates/notes/notes` family to
`crates/<group>/<name>/{core,inbound,outbound}`, add the three crates to
`members` and `[workspace.dependencies]` in the root `Cargo.toml`, nest the new
router in `services/api_service/src/api.rs`, list its handlers in
`api/openapi_doc.rs`, then run `just hakari` and `just gen-api`.

## Continuous integration

Every pull request into `main` or `dev`, and every push to them, runs two
GitHub Actions workflows. Each job runs a `just` recipe, so a failure
reproduces locally with the same command.

| Workflow | Job | Recipe |
| --- | --- | --- |
| CI | Rust lint: fmt, clippy (warnings denied), workspace-hack, crate layers | `just lint_rust` |
| CI | Rust tests against Postgres over TLS; `.sqlx/` cache up to date | `just test_rust`, `just check_sqlx` |
| CI | Web lint, type-check, tests and production build | `just lint_web`, `just test_web` |
| CI | OpenAPI document and generated client up to date | `just gen-api`, then no diff |
| Security | Dependencies: RustSec advisories, licenses, sources; npm audit | `just audit_deps` |
| Security | Secrets in the whole git history (gitleaks) | `just scan_secrets` |
| Security | Static analysis (Semgrep: OWASP Top 10, Rust, TypeScript, Docker, Actions) | `just scan_sast` |
| Security | Lockfile vulnerabilities, Dockerfile misconfigurations, secrets (Trivy); source SBOM | `just scan_files` |
| Security | Image vulnerabilities (Trivy) and image SBOMs | `just scan_images` |
| Security | Dynamic scan of the running stack (OWASP ZAP baseline) | `just docker_up`, `just scan_dast` |
| Security | The workflows themselves (zizmor) | none (run in CI) |

`just scan` runs the four scans that need no running stack. The Security
workflow also runs daily on `main`, because new advisories appear for code
that has not changed. Reports (Semgrep SARIF, ZAP HTML and JSON, CycloneDX
SBOMs) are kept as workflow artifacts for 90 days: they are the evidence a
CASA assessment asks for.

Each workflow ends in one job, **CI result** and **Security result**; those
two are the checks to require before merging into `main` and `dev`. A
finding is accepted only with its reason beside it, in `.config/deny.toml`,
`.config/trivyignore.yaml`, `.config/zap-rules.tsv` or the `scan_sast`
recipe. Dependabot (`.github/dependabot.yml`) opens weekly update pull
requests into `dev`.

## Configuration

`just` and Docker Compose read `.env` (copied from `.env.example` by
`just setup`, which generates a random `POSTGRES_PASSWORD`, puts it in
`DATABASE_URL` too, and generates `EMAIL_ENCRYPTION_KEY`). The values there
are for local development only; Compose refuses to start while
`POSTGRES_PASSWORD` or `EMAIL_ENCRYPTION_KEY` is empty.

To connect to the local database yourself, use TLS and trust the development
CA: `psql "$DATABASE_URL"` works as it is, and a GUI client needs SSL mode
`verify-full` with `docker/postgres/certs/ca.pem` as the CA certificate.

The API reads its configuration from the environment once, at startup:

| Variable | Default | Meaning |
| --- | --- | --- |
| `DATABASE_URL` | required | PostgreSQL connection URL. Must set `sslmode=verify-full` or `verify-ca`; add `sslrootcert=<path>` when the server's CA is not a public one. |
| `EMAIL_ENCRYPTION_KEY` | required | The AES-256 key stored email content is encrypted with: 32 random bytes, base64-encoded. |
| `EMAIL_ENCRYPTION_KEY_PREVIOUS` | none | The key in use before the last rotation, so mail stored under it stays readable. |
| `HOST` | `127.0.0.1` | Address to listen on. The container image sets `0.0.0.0`. |
| `PORT` | `8080` | Port to listen on. |
| `DATABASE_MAX_CONNECTIONS` | `10` | Connection pool size. |
| `PUBLIC_URL` | required | The origin people open the app at, such as `https://gyre.example.com`. Google redirects to `PUBLIC_URL/oauth/callback`. |
| `GOOGLE_CLIENT_ID` | required | The Google OAuth client's id. |
| `GOOGLE_CLIENT_SECRET` | required | The Google OAuth client's secret. |
| `RUST_LOG` | `info` | Log filter. |
| `LOG_FORMAT` | text | `json` for JSON lines; the container image sets it. |

The Privacy Policy states that server logs are deleted after 14 days. If you
run Gyre for other people, set your server's log retention to match, or
change the policy.

## What is not here yet

- **HTTPS for the browser.** nginx listens on plain HTTP, and Compose
  publishes it on `127.0.0.1` only. Sign-in works there because browsers
  treat `localhost` as secure; a deployment needs HTTPS in front. (The
  database connection is TLS already; see Encryption.)
- **Rate limiting.** Nothing throttles sign-in attempts or API calls,
  image fetches included; the cap of 200 images per email is the only
  bound on those.
- **Hiding that a message was opened.** Images are fetched when the
  message is opened, not when it arrives, so a sender can tell. Fetching
  at import would hide it, at the cost of storing every image.
- **Replies, attachments, search and ongoing sync.** The list is a snapshot
  taken at sign-in, and sending is new plain-text messages only.
- **Some email formatting.** `<style>` blocks are removed, so mail that
  depends on them (rather than inline styles) looks plainer than in Gmail,
  and images attached inside a message (`cid:`) are not shown.

## Tooling notes

- `just prepare_db` needs [sqlx-cli](https://crates.io/crates/sqlx-cli) and
  `just hakari` needs [cargo-hakari](https://crates.io/crates/cargo-hakari).
- The layer check needs Python 3.11 or newer.
- The web app pins TypeScript 6: the API client generator uses the TypeScript
  compiler API, which TypeScript 7 no longer ships.
- **Container images are patched at build time.** All three images upgrade
  their OS packages while building, so a rebuild with `--pull` picks up
  whatever security fixes have been released. The web image uses nginx's mainline line (`1.31-alpine-slim`),
  which gets nginx's fixes first. Postgres is the official image with
  `gosu` replaced by Alpine's `su-exec`, which removes the Go runtime that
  image scanners kept flagging, and is flattened so the old binary is gone
  rather than hidden (`docker/postgres/Dockerfile`). Check with
  `trivy image --scanners vuln --severity HIGH,CRITICAL <image>`.

## Contributing

Bug reports and pull requests are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems privately, as described in [SECURITY.md](SECURITY.md).

## License

Gyre is licensed under the [Apache License 2.0](LICENSE).

The license does not grant permission to use the Gyre name or logo, except as needed to describe where the software came from.
