# Process mining: object-centric event logs read from and written to SQLite files, also as bytes in memory
# (serialize, deserialize), and logs extracted from the tables of any SQLite database
REPO=aarkue/rust4pm
COMMIT=3a27365238236bffd718619540b0fc83cd419347
ARGS=(-p process_mining --features "ocel-sqlite,extraction-blueprint" --lib --test ocel_format_roundtrips)
# The modules that use SQLite. Not the tests that read the example logs, which are not in the repository (its CI
# downloads them); two of these would only print that the file is missing, and pass.
FILTER='(test(/::ocel_sql::/) or test(/::extraction::(tests|sqlite_provider)::/) or (binary(ocel_format_roundtrips) and test(/sqlite/))) and not test(/::(test_sqlite_ocel|test_sqlite_ocel_export_order|test_sqlite_ocel_round_trip_order|test_sqlite_export_order_management|test_sqlite_export_p2p|sqlite_import_completes_every_stage|path_import_opens_read_only|container_logistics_imports_every_object|objects_only_in_the_object_table_count_as_progress)$/)'
SYS=0.40.0
