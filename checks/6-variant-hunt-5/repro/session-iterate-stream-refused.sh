#!/usr/bin/env bash
# ChangesetIter::start_strm always fails with SQLITE_MISUSE
exec bash "$(dirname "$0")/../repro.sh" api 'iterate_stream'
