#!/bin/sh
# Turns SSL on in the test PostgreSQL; tls_user only gets in with a certificate.
set -e
for f in ca.pem server.pem server.key; do cp "/tls/$f" "$PGDATA/$f"; done
chmod 600 "$PGDATA/server.key"
cat >> "$PGDATA/postgresql.conf" <<EOF
ssl = on
ssl_ca_file = 'ca.pem'
ssl_cert_file = 'server.pem'
ssl_key_file = 'server.key'
EOF
{ echo "hostssl all tls_user all cert"; echo "host all tls_user all reject"; cat "$PGDATA/pg_hba.conf"; } > /tmp/hba
cat /tmp/hba > "$PGDATA/pg_hba.conf"
psql -U "$POSTGRES_USER" -d "$POSTGRES_DB" -c "CREATE ROLE tls_user LOGIN"
