# Prodex Gateway Backup and Restore Runbook

This runbook records the state backends of the former enterprise gateway. The
commands use the binaries, schema, and storage of that deployment's revision.
The synthetic PostgreSQL restore drill documents the former CI recovery check.

## Scope

Back up all durable tenant-owned gateway state before upgrades, schema changes,
provider credential rotation, or disaster-recovery drills:

- `policy.toml` and non-secret gateway configuration.
- config-publication event, replica, and acknowledgement state in PostgreSQL,
  or its outbox/ack state when the shared filesystem transport is active.
- governance invalidation event, live-replica, and acknowledgement state in
  PostgreSQL.
- virtual-key store.
- usage counters.
- append-only billing ledger.
- audit logs.
- runtime logs when incident reconstruction is required.

Secrets should be restored through the configured secret manager, not copied into
ConfigMaps or Git.

## File backend

The file backend stores state under `PRODEX_HOME` and audit/runtime logs under
their configured directories.

Its billing ledger and migration baseline together form the accounting source,
and the usage snapshot is derived from that state. Back up the ledger, the
usage snapshot, and `gateway-virtual-key-usage.ledger-baseline.json` in one
stopped-service or filesystem-snapshot boundary. The baseline preserves
counters created before ledger-derived rebuilding was introduced and binds
them to the ordered ledger identity prefix. Mixing snapshots or reordering that
prefix fails closed even when its entry count is unchanged. A malformed
non-empty ledger record fails closed on load; do not delete or skip it to make
restore appear healthy. A never-used file backend may have all three accounting
files absent; preserve that zero state instead of synthesizing placeholders.

If the same deployment also uses the shared config-publication transport,
snapshot that shared transport root in the same maintenance window as gateway
state and compact fully acknowledged records after successful drills with:

```bash
prodex-control-plane compact-config-publication --transport <shared-path> --retain 10
```

Backup:

```bash
stamp=$(date -u +%Y%m%dT%H%M%SZ)
mkdir -p backups
prodex quota --all --once >/dev/null # optional health read before snapshot
tar --numeric-owner -C "$PRODEX_HOME" -czf "backups/prodex-home-$stamp.tgz" .
tar --numeric-owner -C "${PRODEX_AUDIT_LOG_DIR:-$PRODEX_HOME}" -czf "backups/prodex-audit-$stamp.tgz" .
tar --numeric-owner -C "${PRODEX_RUNTIME_LOG_DIR:-/tmp}" -czf "backups/prodex-runtime-logs-$stamp.tgz" . || true
tar --numeric-owner -C "${PRODEX_CONFIG_PUBLICATION_TRANSPORT_ROOT:-$PRODEX_HOME}" -czf "backups/prodex-config-publication-$stamp.tgz" config-publication || true
```

Restore:

```bash
systemctl stop prodex-gateway # or scale deployment/compose service to zero
tar -C "$PRODEX_HOME" -xzf backups/prodex-home-<stamp>.tgz
systemctl start prodex-gateway
curl -fsS http://127.0.0.1:4000/readyz
```

Drill acceptance:

- `/readyz` is healthy after restore.
- admin key list returns expected tenant/key metadata.
- ledger query returns the latest known billing rows.
- usage totals rebuilt from the ledger and migration baseline match the
  pre-backup snapshot.
- if shared config-publication transport is enabled, intended gateway replicas
  can still consume or recognize restored publication records correctly.

## SQLite backend

SQLite state is safe to back up online with `VACUUM INTO` or the SQLite backup
API. Do not copy a live database file directly without a filesystem snapshot.

Backup:

```bash
stamp=$(date -u +%Y%m%dT%H%M%SZ)
sqlite3 "$PRODEX_HOME/gateway-state.sqlite" "VACUUM INTO 'backups/gateway-state-$stamp.sqlite';"
sha256sum "backups/gateway-state-$stamp.sqlite" >"backups/gateway-state-$stamp.sqlite.sha256"
```

Restore:

```bash
systemctl stop prodex-gateway
sha256sum -c backups/gateway-state-<stamp>.sqlite.sha256
install -m 0600 backups/gateway-state-<stamp>.sqlite "$PRODEX_HOME/gateway-state.sqlite"
systemctl start prodex-gateway
curl -fsS http://127.0.0.1:4000/readyz
```

Drill acceptance:

- SQLite integrity check passes: `sqlite3 gateway-state.sqlite 'PRAGMA integrity_check;'`.
- tenant-scoped admin reads show only that tenant's keys, usage, and ledger rows.

## PostgreSQL backend

PostgreSQL is the durable source of truth for multi-replica deployments. Use a
consistent dump or your managed database backup facility. Store WAL/PITR backups
outside the cluster. A full database dump includes
`prodex_config_publication_events`, `prodex_config_publication_replicas`, and
`prodex_config_publication_acks`, plus the governance invalidation outbox,
replica, and acknowledgement tables; do not exclude those tables.
It also includes `prodex_enterprise_schema_migrations`, whose phase, actor/build,
timing, and outcome fields are part of the restore provenance.

Backup:

```bash
stamp=$(date -u +%Y%m%dT%H%M%SZ)
pg_dump --format=custom --no-owner --no-privileges "$PRODEX_GATEWAY_POSTGRES_URL" \
  --file "backups/prodex-gateway-$stamp.dump"
pg_dump --schema-only --no-owner --no-privileges "$PRODEX_GATEWAY_POSTGRES_URL" \
  --file "backups/prodex-gateway-schema-$stamp.sql"
sha256sum "backups/prodex-gateway-$stamp.dump" >"backups/prodex-gateway-$stamp.dump.sha256"
```

Restore to a new database first:

```bash
createdb prodex_restore
sha256sum -c backups/prodex-gateway-<stamp>.dump.sha256
pg_restore --dbname prodex_restore --clean --if-exists backups/prodex-gateway-<stamp>.dump
# point a staging gateway at prodex_restore and run smoke checks before cutover
```

Cutover:

1. Freeze writes by denying traffic or scaling gateways to zero.
2. Restore into the production database or promote the restored database.
3. Update `PRODEX_GATEWAY_POSTGRES_URL` through the secret manager.
4. Start gateways and verify `/readyz`, admin tenant scoping, usage counters,
   and ledger summaries.

Drill acceptance:

- no duplicate ledger rows for the same call ID after restore.
- usage totals match ledger summary for sampled tenants.
- cross-tenant admin reads still fail safely.
- every restored configuration-publication acknowledgement references an
  existing event and registered replica.
- every restored governance-invalidation acknowledgement references an
  existing event and registered replica.

### Automated PostgreSQL drill

The former CI recovery gate used this command with its gateway migrator. Git
revision `9ab6de2469770994c4b9a62653a49042cb227656` contains both programs and
the schema used by the drill.

```bash
PRODEX_BACKUP_DRILL_MAX_RECOVERY_POINT_AGE_SECONDS=60 \
PRODEX_BACKUP_DRILL_MAX_RTO_SECONDS=300 \
node scripts/ci/backup-restore-drill.mjs --self-test && node scripts/ci/backup-restore-drill.mjs
```

The command requires Docker plus `psql`, starts disposable PostgreSQL source
and restore databases, invokes
the external migrator, seeds synthetic tenant/accounting records, dumps and
restores them, and verifies every tenant-scoped table covered by the drill. It
also proves that a write made after the backup is absent from the restored
recovery point.
The fingerprint and RLS gate include durable governance invalidation events,
replica leases, and acknowledgement links.
Its recovery-point-age threshold bounds stale logical backups; it is not a WAL
PITR or production RPO measurement. Validate production RPO separately against
the deployment's acknowledged-write cutoff and restored PITR coordinate.

Redacted evidence is written atomically to
`target/backup-restore-drill/evidence.json`. Archive that JSON in the regulated
environment's evidence store. Database URLs, credentials, container IDs, dump
contents, and synthetic tenant identifiers are intentionally excluded.

## Redis backend

Redis is suitable for distributed rate limiting, short-lived cache, and
rebuildable coordination. It is not the preferred durable source of truth for
regulated multi-replica billing. If Redis is used for gateway state, enable AOF
or managed snapshots and treat restore as a consistency drill.

Backup:

```bash
redis-cli --no-auth-warning BGSAVE
redis-cli --no-auth-warning INFO persistence
# copy the managed snapshot/RDB/AOF using your Redis provider tooling
```

Restore:

1. Stop gateway writers.
2. Restore the Redis snapshot/AOF using provider tooling.
3. Start one gateway replica and verify usage/ledger reads.
4. Scale out only after acceptance checks pass.

Drill acceptance:

- usage hashes exist per key instead of one whole-map JSON payload.
- ledger entries are append-only and latest call IDs are present.
- rate-limit counters do not overshoot documented tolerance under a two-replica
  replay test.

## Audit and evidence

For every backup or restore drill, record:

- timestamp, operator, backend, source revision, target revision.
- backup artifact digests and retention class.
- commands executed and exit status.
- `/readyz` result.
- sampled tenant/key/usage/ledger validation results.
- any data loss window or rejected requests during cutover.
- measured RPO and RTO against the deployment's approved thresholds.

Keep drill evidence in the regulated environment's audit store. Do not commit
secrets, raw tokens, or tenant data into this repository.
