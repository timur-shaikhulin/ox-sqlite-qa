#!/usr/bin/env bash
# A parameter too large to copy leaves the connection's error unset and the old bound value in place, and replaces TOOBIG, RANGE and MISUSE with NOMEM
exec bash "$(dirname "$0")/cases.sh" oom '((bind_text|bind_blob|blob_write|deserialize|prepare|exec)@450000|huge_bind_(blob64|text64|range|busy)@unlimited)'
