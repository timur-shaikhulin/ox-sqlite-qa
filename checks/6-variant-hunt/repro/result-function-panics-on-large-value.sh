#!/usr/bin/env bash
# A user function returning a value that cannot be copied into the instance panics instead of failing the statement
exec bash "$(dirname "$0")/cases.sh" oom '((udf_text|udf_blob)@450000|huge_udf_(blob64|text64)@unlimited)'
