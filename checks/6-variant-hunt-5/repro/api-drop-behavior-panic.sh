#!/usr/bin/env bash
# A failed commit of a transaction or savepoint with DropBehavior::Panic returns the error and rolls back; rusqlite panics and leaves the transaction open
exec bash "$(dirname "$0")/../repro.sh" api 'drop_behavior_panic_commit_fails'
