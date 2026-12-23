#!/usr/bin/env bash
# A file that was read-only when the process first opened it stays unusable for new connections after it is made writable: disk I/O error 3850
exec bash "$(dirname "$0")/../repro.sh" files 'writable_after_first_open|writable_after_first_open_attach'
