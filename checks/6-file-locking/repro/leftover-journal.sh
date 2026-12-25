#!/usr/bin/env bash
exec bash "$(dirname "$0")/../repro.sh" backup-restored-after-kill killed-while-new
