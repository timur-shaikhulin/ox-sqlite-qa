#!/usr/bin/env bash
# mimalloc-own-tests.sh in a release build.
PROFILE=release exec bash "$(dirname "$0")/mimalloc-own-tests.sh"
