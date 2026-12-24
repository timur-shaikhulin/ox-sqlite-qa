# The data library of a desktop GIS: reads, edits and writes GeoPackage and MBTiles files, and keeps its
# Shapefile index and spilled rows in SQLite
REPO=opengeos/RustGIS
# The last commit on rusqlite 0.43 (the next one goes to 0.44)
COMMIT=fbabd9ae75fbafe60c5270f3cca1f7a7a5a66a87
ARGS=(-p rustgis-data --lib --test integration)
# The modules that open SQLite databases, and what reads and writes GeoPackages through them; the other
# tests of the library are about formats that have nothing to do with SQLite
FILTER='test(/gpkg|geopackage|mbtiles|sqlite|spill|open_guard/) or test(/^source::(tests|shp)::/) or test(/^export::tests::/) or test(/planetary_crs|extent_query_properties|view_memory/)'
ARGS+=(--cargo-profile release)
