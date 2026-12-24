# A tool for a branchless workflow in Git; the log of all events in a repository (commits, rewrites, moved references) is in SQLite, written by the hooks Git runs and read by each command
REPO=arxanas/git-branchless
COMMIT=425e7c52e3756e5fb00c4e3e0270fe90577b1ee8
TOOLCHAIN=1.97
APT="make gcc gettext libcurl4-gnutls-dev libexpat1-dev zlib1g-dev libssl-dev pkg-config"
ARGS=(--workspace)
# The tests run a Git of their choice; they compare its messages, so it must be
# one of the versions the project tests with (its workflow linux.yml).
ENVIRONMENT=(TEST_GIT=/home/tests/git-2.37.3/git TEST_GIT_EXEC_PATH=/home/tests/git-2.37.3)
prepare() {
  git clone -q --depth 1 --branch v2.37.3 https://github.com/git/git /home/tests/git-2.37.3
  make -s -j4 -C /home/tests/git-2.37.3 >/dev/null
}
