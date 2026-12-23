# A company network in one small container: PostgreSQL that logs in with
# Kerberos, its KDC, a SOCKS5 proxy and an HTTP one, both with a password.
FROM postgres:16-alpine
RUN apk add --no-cache krb5-server krb5 dante-server tinyproxy
COPY start.sh /start.sh
ENTRYPOINT ["sh", "/start.sh"]
