#!/usr/bin/env bash
# ox-rusqlite: a shared in-memory database is not shared with the memdb VFS, the SHARED_CACHE flag or reordered URI parameters
exec bash "$(dirname "$0")/cases.sh" os 'shared_memdb_vfs|shared_cache_by_open_flag|shared_cache_uri_parameter_order|shared_memory_uri\.other_param_order'
