#!/usr/bin/env bash
#
# Creates the TLS certificates the local Postgres needs, in
# docker/postgres/certs/:
#
#   ca.pem       the development CA. Clients trust this (`sslrootcert`).
#   ca.key       the CA's private key. Only this script uses it.
#   server.pem   Postgres's certificate, signed by the CA.
#   server.key   Postgres's private key.
#
# Does nothing when they already exist; pass --force to replace them. The
# files are for local development only and are ignored by git. Never use
# them anywhere else: anyone holding ca.key can impersonate the database.

set -euo pipefail

certs="$(cd "$(dirname "$0")" && pwd)/certs"

if [ "${1:-}" != "--force" ] && [ -f "$certs/ca.pem" ] && [ -f "$certs/server.pem" ] && [ -f "$certs/server.key" ]; then
    exit 0
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

mkdir -p "$certs"
umask 077

# The CA: allowed to sign certificates and nothing else.
cat > "$work/ca.cnf" <<'CNF'
[req]
distinguished_name = dn
x509_extensions = v3_ca
prompt = no
[dn]
CN = Gyre local development CA
[v3_ca]
basicConstraints = critical, CA:TRUE, pathlen:0
keyUsage = critical, keyCertSign, cRLSign
subjectKeyIdentifier = hash
CNF

openssl ecparam -name prime256v1 -genkey -noout -out "$certs/ca.key"
openssl req -x509 -new -key "$certs/ca.key" -sha256 -days 3650 \
    -config "$work/ca.cnf" -out "$certs/ca.pem"

# The server certificate. Clients check the name they connected to against
# these: `postgres` inside the Compose network, `localhost` from the host.
cat > "$work/server.cnf" <<'CNF'
[req]
distinguished_name = dn
prompt = no
[dn]
CN = postgres
[v3_server]
basicConstraints = critical, CA:FALSE
keyUsage = critical, digitalSignature
extendedKeyUsage = serverAuth
subjectAltName = DNS:postgres, DNS:localhost, IP:127.0.0.1, IP:::1
CNF

openssl ecparam -name prime256v1 -genkey -noout -out "$certs/server.key"
openssl req -new -key "$certs/server.key" -config "$work/server.cnf" -out "$work/server.csr"
openssl x509 -req -in "$work/server.csr" -sha256 -days 825 \
    -CA "$certs/ca.pem" -CAkey "$certs/ca.key" -CAcreateserial -CAserial "$work/ca.srl" \
    -extfile "$work/server.cnf" -extensions v3_server -out "$certs/server.pem" 2>/dev/null

# Certificates are public; keys stay private to this user. The Postgres
# container copies server.key to a place it owns before using it.
chmod 644 "$certs/ca.pem" "$certs/server.pem"
chmod 600 "$certs/ca.key" "$certs/server.key"

echo "created development certificates in $certs"
