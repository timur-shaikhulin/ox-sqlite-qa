#!/usr/bin/env bash
# Libraries that keep a copy of a Name (tokio-rusqlite-new) do not compile with ox-rusqlite: as_cstr() is a Cow, not something that derefs to CStr first
exec bash "$(dirname "$0")/probe.sh" name_to_owned.rs modern_sqlite
