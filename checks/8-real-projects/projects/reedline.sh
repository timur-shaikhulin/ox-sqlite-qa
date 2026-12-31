# The line editor of Nushell; its history can be kept in SQLite (WAL, read-only and immutable opens, several sessions)
REPO=nushell/reedline
COMMIT=6e55b7d0876edce5998c56ef2963e1592e29dcd6
# (all features but system_clipboard, whose test needs a display)
ARGS=(--features sqlite,bashisms)
# (the tests of what it paints compare a real terminal's codes)
ENVIRONMENT=(TERM=xterm-256color)
OLD_API=1
