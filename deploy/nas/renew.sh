#!/bin/sh
# Only the NAS image uses this private, single-purpose CA. A user-supplied
# certificate without a local CA key remains under the operator's control.
set -eu
umask 077
cd "$1"
test -s ca.key || exit 0
if test -s server.crt && openssl x509 -in server.crt -checkend 2592000 -noout >/dev/null; then
    exit 0
fi
ip="$(cat server.ip)"
case "$ip" in ''|*[!0-9.]*) echo 'IPv4 address required' >&2; exit 1;; esac
tmp="$(mktemp -d .renew-XXXXXX)"
trap 'rm -f "$tmp/csr" "$tmp/extensions" "$tmp/leaf.crt"; rmdir "$tmp"' EXIT
openssl req -new -key server.key -subj "/CN=$ip" -out "$tmp/csr"
printf 'subjectAltName=IP:%s\nbasicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\n' "$ip" > "$tmp/extensions"
openssl x509 -req -in "$tmp/csr" -CA ca.crt -CAkey ca.key -set_serial "0x$(openssl rand -hex 16)" \
    -days 365 -sha256 -extfile "$tmp/extensions" -out "$tmp/leaf.crt"
openssl verify -CAfile ca.crt -verify_ip "$ip" "$tmp/leaf.crt"
mv -f "$tmp/leaf.crt" server.crt
