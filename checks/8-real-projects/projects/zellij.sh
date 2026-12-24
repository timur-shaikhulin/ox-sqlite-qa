# A terminal multiplexer; the index of its sessions and the login tokens of its web server are in SQLite
REPO=zellij-org/zellij
COMMIT=f9f665b2fd9246c91a6071ac755ba2aca4de28fe
TOOLCHAIN=1.95.0
APT="libssl-dev pkg-config"
ARGS=(-p zellij-utils -p zellij-client --lib --features zellij-client/web_server_capability)
# The other tests (well over a thousand: layouts, key bindings, input) open no database.
FILTER='test(/session_index::/) or test(/web_client_tests::/)'
# The web server's tests are marked #[serial]: they share one token database
# in the user's data folder. That mark does not hold between processes.
THREADS=1
