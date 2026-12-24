#!/usr/bin/env bash
# Cargo refuses ox-rusqlite with six of the features that rusqlite has, buildtime_bindgen among them; the document says that all are accepted
exec bash "$(dirname "$0")/../repro.sh" api 'feature_buildtime_bindgen|feature_names_of_other_builds'
