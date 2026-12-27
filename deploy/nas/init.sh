#!/bin/sh
# Run once with an empty private directory. No private material on stdout.
set -eu
umask 077
cd /private
for file in server.key server.crt ca.crt ca.key server.ip access.key; do
    test ! -e "$file" || { echo "NAS credentials already exist" >&2; exit 1; }
done
ip="$1"
case "$ip" in ''|*[!0-9.]*) echo 'IPv4 address required' >&2; exit 1;; esac
printf '%s\n' "$ip" >server.ip
openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:prime256v1 -out ca.key
openssl req -new -x509 -key ca.key -days 3650 -sha256 -subj '/CN=Course Navigator Private Root' \
    -addext 'basicConstraints=critical,CA:TRUE,pathlen:0' -addext 'keyUsage=critical,keyCertSign,cRLSign' -out ca.crt
openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:prime256v1 -out server.key
sh /app/renew.sh /private
openssl rand -hex 32 >access.key
