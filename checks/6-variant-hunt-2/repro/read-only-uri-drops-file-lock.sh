#!/usr/bin/env bash
# Reading a database through a mode=ro URI or ATTACH drops the process's file lock: another process can write during a write transaction, and its row is lost
exec bash "$(dirname "$0")/../repro.sh" api 'second_process_write_after_uri_ro_read|second_process_write_after_attach_uri_ro_read'
