#!/usr/bin/env bash
# After a refused COMMIT of a connection that has the file attached, new readers of the file get in and the next COMMIT is refused again
exec bash "$(dirname "$0")/../repro.sh" waits 'pending_far_(select|cursor|blob|fresh_prepare|user_version|serialize|backup_source)'
