# Firefox's components for mobile: history and bookmarks, address bar suggestions, extension storage, synced tabs, all in SQLite
REPO=mozilla/application-services
COMMIT=a6b1d205afbf7cf118051ce97705ceb1c69288c2
# (logins, autofill and sync15's own tests need a built NSS library)
ARGS=(-p places -p places-integration-tests -p suggest -p webext-storage -p tabs -p relevancy -p breach-alerts -p sql-support)
OLD_API=1
