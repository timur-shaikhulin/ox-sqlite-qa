# Scratch: the same, with 20 hooks more just before the test ends, so that writes are left over more often
. "$here/projects/ab-1.sh"
ENVIRONMENT=(MORE_HOOKS=20)
ROUNDS=14
