# syntax=docker/dockerfile:1
#
# Builds the web app and serves it with nginx, which also proxies /api to the
# API service:
#   docker build -f docker/web.Dockerfile --build-arg GIT_SHA="$(git rev-parse HEAD)" .

FROM node:26-alpine AS builder
WORKDIR /app

# Install dependencies first so the layer is reused until a manifest changes.
COPY package.json package-lock.json ./
COPY apps/web/package.json apps/web/package.json
RUN --mount=type=cache,target=/root/.npm npm ci

COPY apps/web apps/web
# The commit being built, shown in Settings' About section. Optional: a hex
# hash or nothing. Declared after `npm ci` so the dependency layer is reused.
ARG GIT_SHA
RUN npm run build --workspace apps/web

# The unprivileged image runs as a non-root user and listens on 8080. The
# mainline line (1.31) gets nginx's security fixes first, and the slim
# variant leaves out modules and tools this app does not use (njs, image
# filters, curl), which is fewer things to patch.
FROM nginxinc/nginx-unprivileged:1.31-alpine-slim AS runner

# Every package, nginx included, at its latest security release. The image
# runs as an unprivileged user, so upgrading needs root for this one step.
# Rebuild with `--pull` to start from the newest base image as well.
USER root
RUN apk upgrade --no-cache
USER 101

# The image renders /etc/nginx/templates/*.template with the environment at
# startup, which is how API_UPSTREAM reaches the config.
COPY docker/nginx/default.conf.template /etc/nginx/templates/default.conf.template
COPY docker/nginx/security-headers.conf /etc/nginx/snippets/security-headers.conf
COPY --from=builder /app/apps/web/dist /usr/share/nginx/html

ENV API_UPSTREAM=http://api_service:8080
EXPOSE 8080
