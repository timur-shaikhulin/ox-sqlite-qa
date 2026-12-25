# A session manager for coding agents; keeps the agents' events, transcripts, suggestions and plugin data in SQLite
REPO=agent-of-empires/agent-of-empires
COMMIT=aab46f389bcea7bef4186224eb176814eae11ebd
TOOLCHAIN=1.100.1
APT="tmux jq cmake pkg-config perl"
# The crate with the stores (as in the project's own CI, with OpenSSL and liblzma built from source)
ARGS=(-p aoe-core --lib --features vendored)
# The modules that open databases; the others drive git, tmux and containers
FILTER='test(/^acp::/) or test(/^events::/) or test(/^plugin::/) or test(/^migrations::/) or test(/hermes/) or test(/opencode/) or test(/container_config/)'
