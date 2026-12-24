#!/usr/bin/env bash
# A busy handler that has said no is asked once more in the same call
exec bash "$(dirname "$0")/../repro.sh" waits 'handler_again_after_no'
