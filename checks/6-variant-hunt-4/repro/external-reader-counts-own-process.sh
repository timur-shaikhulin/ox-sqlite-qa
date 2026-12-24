#!/usr/bin/env bash
# SQLITE_FCNTL_EXTERNAL_READER reports a reader in another process when the reader is another Library of the same process
exec bash "$(dirname "$0")/../repro.sh" shm 'api_external_reader'
