#!/usr/bin/env bash
# Checks the configuration of Prometheus and tests its alert rules.
set -euo pipefail
cd "$(dirname "$0")/../monitoring"
docker run --rm --label ai-agent=true --entrypoint sh -w /etc/prometheus \
  -v "$PWD/prometheus.yml:/etc/prometheus/prometheus.yml:ro" -v "$PWD/alerts.yml:/etc/prometheus/alerts.yml:ro" \
  -v "$PWD/alerts.test.yml:/etc/prometheus/alerts.test.yml:ro" "$(bash ../image.sh prom/prometheus)" -ec '
    promtool check config prometheus.yml
    promtool test rules alerts.test.yml'
