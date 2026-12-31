# A bookmark store for shell commands; commands, their usage and completions are in SQLite, ranked by queries with functions of its own (regexp) and window functions
REPO=lasantosr/intelli-shell
COMMIT=d7ed15373ba9c00ec41c46ec2529cdf8adcfe8d3
APT="cmake pkg-config perl"
ARGS=(--lib)
# Only these parts have tests that open the database (the others are parsers,
# the terminal and SSH sessions).
FILTER='test(/^(storage|service|process|app|component)::/)'
OLD_API=1
