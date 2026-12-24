#!/usr/bin/env bash
# A WAL database that another connection has open cannot be attached when its files are not writable any more, or with readonly_shm=1: disk I/O error (5386)
exec bash "$(dirname "$0")/../repro.sh" files 'shm_read_only_beside_writer|shm_not_writable_beside_writer'
