# Task runner for the Gyre workspace. `just` lists every recipe.
#
# Recipes run from the repository root and read `.env` (see `.env.example`),
# so `DATABASE_URL` and the Postgres settings reach cargo, sqlx and Compose.
# Compose resolves build contexts and `.env` against the repository root too.

set dotenv-load := true
set shell := ["bash", "-euo", "pipefail", "-c"]

compose := "docker compose --project-directory ."
compose_dbs := compose + " -f docker/docker-compose-databases.yml"
compose_stack := compose + " -f docker/docker-compose.yml"
openapi_json := "apps/web/src/lib/service-clients/api-service/openapi.json"

# List the recipes.
default:
    @just --list --unsorted

# ---- Setup ------------------------------------------------------------------

# Prepare a fresh checkout: `.env`, development TLS certificates, npm packages.
setup: dev_certs env_file
    npm install

# An existing `.env` is left alone.
# Create `.env` from `.env.example` with a random database password and email key.
env_file:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ ! -f .env ]; then
        password="$(openssl rand -hex 24)"
        email_key="$(openssl rand -base64 32)"
        (umask 077 && sed \
            -e "s/^POSTGRES_PASSWORD=$/POSTGRES_PASSWORD=${password}/" \
            -e "s#^DATABASE_URL=\"postgres://gyre:@#DATABASE_URL=\"postgres://gyre:${password}@#" \
            -e "s#REPO_ROOT#$(pwd)#" \
            -e "s#^EMAIL_ENCRYPTION_KEY=\$#EMAIL_ENCRYPTION_KEY=${email_key}#" \
            .env.example > .env)
    fi

# Create the TLS certificates the local Postgres needs, if they are missing.
dev_certs:
    docker/postgres/dev-certs.sh

# ---- Database ---------------------------------------------------------------

# Start Postgres and wait until it accepts connections.
run_dbs: dev_certs
    {{ compose_dbs }} up --detach --wait

# Stop Postgres. Its data volume is kept.
stop_dbs:
    {{ compose_dbs }} down

# Apply pending migrations to the database `DATABASE_URL` names.
migrate_db: run_dbs
    cargo run --package gyre_db_client --bin gyre_db_migrate

# Refresh the committed `.sqlx/` query cache after changing a query or a migration.
prepare_db: migrate_db
    cargo sqlx prepare --workspace -- --all-targets

# Fail if the committed `.sqlx/` query cache is out of date.
check_sqlx: migrate_db
    cargo sqlx prepare --check --workspace -- --all-targets

# ---- Run --------------------------------------------------------------------

# Run the API service on the host against the local Postgres.
run: run_dbs
    cargo run --package api_service

# Run the web app's dev server.
web:
    npm run dev --workspace @gyre/web

# Build and start the full stack (Postgres, API service, nginx) in Docker.
docker_up: dev_certs
    GIT_SHA="$(git rev-parse HEAD 2>/dev/null || true)" {{ compose_stack }} up --build --detach --wait

# Stop the full Docker stack. Its data volume is kept.
docker_down:
    {{ compose_stack }} down

# ---- Generated code ---------------------------------------------------------

# Write the OpenAPI document into `apps/web` and regenerate the TypeScript client.
gen-api:
    cargo run --package api_service --bin api_service_openapi > {{ openapi_json }}
    npm run gen-api --workspace @gyre/web

# Regenerate the workspace-hack crate after changing dependencies or features.
hakari:
    cargo hakari generate
    cargo hakari manage-deps --yes

# ---- Checks -----------------------------------------------------------------

# Format Rust and web sources.
fmt:
    cargo fmt --all
    npm run fix --workspace @gyre/web

# Fail if the workspace-hack crate is out of date.
check_hakari:
    cargo hakari generate --diff
    cargo hakari manage-deps --dry-run
    cargo hakari verify

# Fail if a crate breaks the layering rules in `.config/layers.toml`.
check_layers:
    python3 -m unittest discover --start-directory checks --pattern 'test_*.py' --quiet
    python3 checks/run.py

# Lint Rust: formatting, clippy with warnings denied, the workspace-hack crate and crate layers.
lint_rust: check_hakari check_layers
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- --deny warnings

# Lint and type-check the web app.
lint_web:
    npm run lint --workspace @gyre/web
    npm run type-check --workspace @gyre/web

# Run every linter.
lint: lint_rust lint_web

# Run the Rust tests. Database tests need Postgres, so it is started first.
test_rust: run_dbs
    cargo test --workspace --locked

# Run the web app's tests.
test_web:
    npm run test --workspace @gyre/web

# Run every test.
test: test_rust test_web

# Everything CI runs: linters, then tests.
check: lint test

# ---- Security scans ---------------------------------------------------------
#
# CI runs each of these on every pull request into `main` or `dev` (see
# .github/workflows/security.yml). Reports go to target/scans/. Accepted
# findings live in .config/deny.toml and .config/trivyignore.yaml, each with
# its reason; gitleaks' in .gitleaksignore; Semgrep's are the `--exclude-rule`
# lines below.

semgrep_image := "semgrep/semgrep:1.189.0@sha256:2408c330d17e5454690bb878ecbe48161ca20dca131c763128f0dc4b01e27d40"
zap_image := "ghcr.io/zaproxy/zaproxy:2.17.1@sha256:d0fa70b1d435b883ed66ab97f8b50a5406dc75e9fbaeef80a8884293c8f9437c"
# Where ZAP reaches the stack from inside its container. On Linux (CI) the
# container shares the host network; Docker Desktop needs host.docker.internal.
zap_target := env("ZAP_TARGET", "http://localhost:" + env("WEB_PORT", "3000"))
zap_network := env("ZAP_NETWORK", "host")

# Every security scan that needs no running stack.
scan: audit_deps scan_secrets scan_sast scan_files

# cargo-deny: advisories (vulnerable, unmaintained, yanked), licenses, sources.
# npm audit: fails on an advisory of any severity.
# Fail on a dependency with a known vulnerability or a disallowed license or source.
audit_deps:
    cargo deny check --config .config/deny.toml
    npm audit --audit-level=low

# Secrets anywhere in the git history.
scan_secrets:
    gitleaks git --redact --no-banner --exit-code 1 .

# Static analysis of the Rust, TypeScript, Dockerfiles, nginx and workflows.
scan_sast:
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p target/scans
    # Excluded rules, with the reason for each:
    # - detected-google-oauth-access-token: matches the fake `ya29.*`
    #   tokens in tests; gitleaks (scan_secrets) is the secret scanner.
    # - request-host-used: nginx forwards `Host`, but the API builds every
    #   redirect from PUBLIC_URL and never reads `Host`.
    # - missing-user, missing-user-entrypoint: the Postgres image drops to
    #   the postgres user in its entrypoint; Trivy checks the same thing
    #   with a per-file exception (.config/trivyignore.yaml).
    docker run --rm --volume "$PWD:/src" --workdir /src {{ semgrep_image }} \
        semgrep scan --metrics=off --error --severity ERROR --severity WARNING \
        --config p/default --config p/owasp-top-ten --config p/rust \
        --config p/typescript --config p/dockerfile --config p/github-actions \
        --exclude node_modules --exclude target --exclude secrets \
        --exclude .env --exclude docker/postgres/certs --exclude '**/generated/**' \
        --exclude-rule generic.secrets.security.detected-google-oauth-access-token.detected-google-oauth-access-token \
        --exclude-rule generic.nginx.security.request-host-used.request-host-used \
        --exclude-rule dockerfile.security.missing-user.missing-user \
        --exclude-rule dockerfile.security.missing-user-entrypoint.missing-user-entrypoint \
        --sarif-output target/scans/semgrep.sarif --text

# Trivy over the tree: lockfile vulnerabilities, Dockerfile misconfigurations
# and secrets. Fails on HIGH or CRITICAL.
# Scan files for vulnerable packages, misconfigurations and secrets; write a source SBOM.
scan_files:
    trivy fs --quiet --exit-code 1 --severity HIGH,CRITICAL \
        --scanners vuln,misconfig,secret --ignorefile .config/trivyignore.yaml \
        --skip-dirs node_modules,target,secrets,docker/postgres/certs --skip-files .env \
        .
    mkdir -p target/scans
    trivy fs --quiet --format cyclonedx --output target/scans/sbom-source.cdx.json \
        --skip-dirs node_modules,target,secrets,docker/postgres/certs --skip-files .env \
        .

# Fails on a fixable HIGH or CRITICAL vulnerability; writes a CycloneDX SBOM per image.
# Build the stack's images and scan each one.
scan_images: dev_certs
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p target/scans
    GIT_SHA="$(git rev-parse HEAD 2>/dev/null || true)" {{ compose_stack }} build --pull
    for image in gyre-api_service gyre-web gyre-postgres:local; do
        name="${image%%:*}"
        trivy image --quiet --exit-code 1 --severity HIGH,CRITICAL --ignore-unfixed \
            --scanners vuln "$image"
        trivy image --quiet --format cyclonedx --output "target/scans/sbom-${name}.cdx.json" "$image"
    done

# OWASP ZAP baseline: it crawls the app and checks every response passively.
# Rules marked FAIL in .config/zap-rules.tsv fail the scan.
# Dynamic scan of the running stack (start it with `just docker_up` first).
scan_dast:
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p target/scans/zap
    cp .config/zap-rules.tsv target/scans/zap/rules.tsv
    # ZAP runs as its own user and writes its reports here.
    chmod 777 target/scans/zap
    docker run --rm --network {{ zap_network }} --volume "$PWD/target/scans/zap:/zap/wrk" \
        {{ zap_image }} zap-baseline.py -t "{{ zap_target }}" -c rules.tsv -I \
        -r report.html -J report.json
