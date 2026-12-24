# The core of the Delta Chat messenger; accounts, chats, messages, keys and queues are all in SQLite
REPO=chatmail/core
COMMIT=7fa0f0d36ab88c266c95b50c4075912f0eb240fe
APT="libssl-dev pkg-config"
# (without the default feature, which compiles its own OpenSSL)
ARGS=(--release -p deltachat --no-default-features)
# Not what needs SQLCipher, which neither side has: databases with a passphrase, and
# backups, written and read with sqlcipher_export(). Not the peer channels, which
# need relay servers on the internet (but one that opens no channel).
FILTER='not (test(/^imex::/) or test(/passphrase$/) or test(/::test_encrypted_account$/) or test(/::test_autocrypt2_import_/) or test(/::test_get_overlay$/) or test(/::test_restore_backup_after_60_days$/) or test(/^tests::account_events::test_(import|receive)_backup$/) or (test(/^peer_channels::/) and not test(/uninitialized$/)))'
