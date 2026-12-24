# rtk: command-line proxy that shortens tool output for LLMs; its usage history and its recall store are SQLite files
REPO=rtk-ai/rtk
COMMIT=a73d9bb7546d175c1fcf2cf3bc9a0dd3e1bd6caa
TOOLCHAIN=1.100.0          # it denies all warnings: no newer compiler
APT="fish"
ARGS=(-p rtk)
# without about 2300 unit tests of parsers for other tools' output, which open no database
# (every rtk that the integration tests start writes to its own database)
FILTER='not (kind(lib) and test(/^(cmds|parser|learn)::/))'
ARGS+=(--cargo-profile release)
FILTER='binary(/hook_config_io_test|hook_detection_multi_agent_test|hook_warning_scope_test|hook_decision_protocol_test|init_dependency_test/)'
