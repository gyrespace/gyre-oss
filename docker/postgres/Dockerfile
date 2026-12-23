# syntax=docker/dockerfile:1
#
# The official Postgres image, patched:
#   docker build -f docker/postgres/Dockerfile .
#
# - Every Alpine package is upgraded to its latest security release.
# - `gosu`, which the image's entrypoint uses once to drop from root to the
#   postgres user, is replaced by Alpine's `su-exec`. It takes the same
#   arguments (`gosu postgres <command>`), and it is a small C program
#   kept up to date by Alpine, where the image's `gosu` is a Go binary whose
#   bundled Go runtime lags behind its security fixes.
# - The result is flattened into one layer, so the replaced files are gone
#   from the image itself and not just hidden by a later layer, where image
#   scanners would still find and report them.
#
# Rebuild with `--pull` to start from the newest base image as well.

FROM postgres:18-alpine AS patched

RUN apk upgrade --no-cache \
    && apk add --no-cache su-exec \
    && rm /usr/local/bin/gosu \
    && ln -s "$(command -v su-exec)" /usr/local/bin/gosu

FROM scratch

COPY --from=patched / /

# The official image's settings, which a copy of its files does not carry.
# Keep them in step with `docker image inspect postgres:18-alpine`.
ENV PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    LANG=en_US.utf8 \
    PG_MAJOR=18 \
    PGDATA=/var/lib/postgresql/18/docker
VOLUME /var/lib/postgresql
STOPSIGNAL SIGINT
EXPOSE 5432
ENTRYPOINT ["docker-entrypoint.sh"]
CMD ["postgres"]
