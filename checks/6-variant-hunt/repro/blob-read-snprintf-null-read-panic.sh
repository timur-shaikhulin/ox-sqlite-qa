#!/usr/bin/env bash
# sqlite3_blob_read and sqlite3_snprintf panic with 'read through a null pointer' when the buffer does not fit the instance's memory
exec bash "$(dirname "$0")/cases.sh" oom '(blob_read|snprintf)@450000'
