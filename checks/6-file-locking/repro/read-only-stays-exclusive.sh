#!/usr/bin/env bash
exec bash "$(dirname "$0")/../repro.sh" read-only-after-migration
