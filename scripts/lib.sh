# Shared by backup.sh and restore.sh. Changes to the root of the repository.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
umask 077
# The address of the database without its password, which goes to PGPASSWORD so that no process shows it
url=$(sed -n 's/^LIVEC_DATABASE_URL=//p' .env) login=${url%@*} password=${login#*://*:}
database=${login%":$password"}@${url##*@}
PGPASSWORD=$(printf '%b' "${password//%/\\x}")
export PGPASSWORD
postgres() { docker compose run --rm -T --no-deps -e PGPASSWORD postgres "$@"; }
# In the image of the service, whose user owns the recordings
recordings() { docker compose run --rm -T --no-deps --entrypoint "$1" api "${@:2}"; }
# Older servers refuse what pg_restore sends
check_database() {
  [ "$(postgres psql -Xqtc 'show server_version_num' -d "$database")" -ge 170000 ] || { echo "the database needs PostgreSQL 17 or later" >&2; exit 1; }
}
