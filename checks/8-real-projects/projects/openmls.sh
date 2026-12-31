# An MLS (group messaging) library; its group tests run with the state kept in SQLite
REPO=openmls/openmls
COMMIT=a5570bdc75b07a8a35a870eceea53704c1d5bc1b
ARGS=(-p openmls -p openmls_sqlite_storage --no-default-features --features openmls/sqlite-provider,openmls/libcrux-provider,openmls/virtual-clients-draft,openmls/virtual-clients-draft-test-dependencies)
# The other tests are the same ones with the state in memory, without SQLite.
FILTER='package(openmls_sqlite_storage) or test(/_sqlite_/) or test(test_storage_compatibility)'
OLD_API=1
