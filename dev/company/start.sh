#!/bin/sh
set -e
cat > /etc/krb5.conf <<'X'
[libdefaults]
  default_realm = SONDA.TEST
[realms]
  SONDA.TEST = { kdc = 127.0.0.1 }
X
mkdir -p /var/lib/krb5kdc
cat > /var/lib/krb5kdc/kdc.conf <<'X'
[kdcdefaults]
  kdc_tcp_ports = 88
[realms]
  SONDA.TEST = { max_life = 10h }
X
export KRB5_KDC_PROFILE=/var/lib/krb5kdc/kdc.conf
if [ ! -f /var/lib/krb5kdc/principal ]; then
  kdb5_util create -s -r SONDA.TEST -P sonda
  kadmin.local -q "addprinc -randkey ana@SONDA.TEST"
  kadmin.local -q "addprinc -randkey postgres/localhost@SONDA.TEST"
fi
rm -f /out/ana.keytab /etc/postgres.keytab
kadmin.local -q "ktadd -k /out/ana.keytab ana@SONDA.TEST"
kadmin.local -q "ktadd -k /etc/postgres.keytab postgres/localhost@SONDA.TEST"
chown postgres /etc/postgres.keytab
chmod 644 /out/ana.keytab
krb5kdc

adduser -D -H sonda 2>/dev/null || true
echo sonda:sonda | chpasswd
cat > /etc/sockd.conf <<'X'
logoutput: stderr
internal: 0.0.0.0 port = 1080
external: eth0
socksmethod: username
user.privileged: root
user.unprivileged: nobody
client pass { from: 0.0.0.0/0 to: 0.0.0.0/0 }
socks pass { from: 0.0.0.0/0 to: 0.0.0.0/0 }
X
sockd -D
cat > /etc/tinyproxy/tinyproxy.conf <<'X'
Port 8080
Listen 0.0.0.0
Timeout 600
BasicAuth sonda sonda
X
tinyproxy

cat > /docker-entrypoint-initdb.d/00-kerberos.sh <<'X'
sed -i '1i host all ana all gss include_realm=0 krb_realm=SONDA.TEST' "$PGDATA/pg_hba.conf"
psql -U "$POSTGRES_USER" -d "$POSTGRES_DB" -c 'CREATE ROLE ana LOGIN; CREATE TABLE people (id int PRIMARY KEY, name text); INSERT INTO people SELECT g, chr(64 + g) FROM generate_series(1, 5) g; GRANT SELECT ON people TO ana; GRANT CREATE ON DATABASE loja TO ana'
X
exec docker-entrypoint.sh postgres -c krb_server_keyfile=/etc/postgres.keytab
