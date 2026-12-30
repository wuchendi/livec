#!/usr/bin/env bash
# Checks the configuration of Prometheus and what the service writes for Alertmanager, and tests the alert rules.
source "$(dirname "$0")/lib.sh"
docker run --rm --label ai-agent=true --entrypoint sh -w /etc/prometheus \
  -v "$PWD/deploy/monitoring/prometheus.yml:/etc/prometheus/prometheus.yml:ro" -v "$PWD/deploy/monitoring/alerts.yml:/etc/prometheus/alerts.yml:ro" \
  -v "$PWD/checks/alerts.test.yml:/etc/prometheus/alerts.test.yml:ro" "$(image prom/prometheus)" -ec '
    promtool check config prometheus.yml
    promtool test rules alerts.test.yml'
docker run --rm --label ai-agent=true --entrypoint amtool -v "$PWD/crates/livec-api/src/modules/notification/alertmanager.example.json:/alertmanager.json:ro" \
  "$(image prom/alertmanager)" check-config /alertmanager.json
