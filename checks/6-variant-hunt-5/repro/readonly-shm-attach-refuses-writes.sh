#!/usr/bin/env bash
# A WAL database attached with readonly_shm=1 beside a connection that writes it cannot be written (8)
exec bash "$(dirname "$0")/../repro.sh" files 'readonly_shm_beside_writer_writes'
