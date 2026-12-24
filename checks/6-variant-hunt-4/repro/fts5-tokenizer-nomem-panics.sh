#!/usr/bin/env bash
# registering an FTS5 tokenizer panics when there is no memory for it, instead of returning SQLITE_NOMEM
exec bash "$(dirname "$0")/../repro.sh" core 'nomem_fts5_tokenizer|nomem_fts5_tokenizer_v2'
