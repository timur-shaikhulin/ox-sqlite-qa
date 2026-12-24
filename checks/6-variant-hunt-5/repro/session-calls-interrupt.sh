#!/usr/bin/env bash
# Session calls and interrupt(): one raised while nothing runs stops the next apply, changeset, patchset or diff; one raised while they wait for a lock is ignored
exec bash "$(dirname "$0")/../repro.sh" waits 'idle_interrupt_(apply|changeset|patchset|diff)|interrupt_(changeset|patchset|diff)'
