#!/usr/bin/env bash
# A write to a database whose folder was deleted while it was open: how long it takes.
exec bash "$(dirname "$0")/probe.sh" deleted_folder.rs bundled
