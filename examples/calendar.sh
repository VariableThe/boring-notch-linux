#!/usr/bin/env bash
# An inert fixture showing the helper protocol. Argument 1 is the local date.
set -eu
[[ ${1:-} =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || exit 64
printf '{"status":"ok","events":[{"start":"%sT09:30:00","summary":"Example event"}]}\n' "$1"
