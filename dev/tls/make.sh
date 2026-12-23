#!/bin/sh
# Certificates for the test databases, made on this computer and never
# committed: an authority, one for the servers and one for a client called
# "tls_user". Run it before `docker compose up`.
set -e
cd "$(dirname "$0")"
[ -f out/client.pem ] && exit 0
rm -rf out && mkdir out && cd out
openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -subj "/CN=Sonda test authority" -keyout ca.key -out ca.pem 2>/dev/null
sign() {
  openssl req -newkey rsa:2048 -nodes -subj "/CN=$2" -keyout "$1.key" -out "$1.csr" 2>/dev/null
  printf 'subjectAltName=%s\nextendedKeyUsage=serverAuth,clientAuth\n' "$3" > "$1.ext"
  openssl x509 -req -in "$1.csr" -CA ca.pem -CAkey ca.key -CAcreateserial -days 3650 -extfile "$1.ext" -out "$1.pem" 2>/dev/null
}
sign server localhost DNS:localhost
sign client tls_user DNS:tls_user
rm -f ./*.csr ./*.ext
# The servers read them with users of their own.
chmod 644 ./*
