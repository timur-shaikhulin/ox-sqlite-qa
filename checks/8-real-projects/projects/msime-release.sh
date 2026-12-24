# The engine of an input method for Chinese and other languages: dictionaries, learned words, rankings and
# their journal are in SQLite (WAL, backup, query plans); and the program that builds the dictionaries
# The patch gives the counting allocator of the tests the method `alloc_zeroed` (it counts the same as
# before). Without it each open database of ox-sqlite takes 4 GiB of real memory: a limit its README names.
REPO=metasequoiaime/msime
COMMIT=4d61487564dbc31b290427235948931d29ee38e1
# (rust-toolchain.toml pins it; some tests have a budget of allocations)
TOOLCHAIN=1.97.1
ARGS=(-p msime-engine -p msime-dict-builder)
# Not the modules of the engine that use no SQLite: readings, segmentation, the lattice, handwriting, ...
FILTER='not (package(msime-engine) and (test(/^(japanese|korean|handwriting|vietnamese|tibetan|pinyin|punctuation|ordering|offensive_placement|helpcode|touch|text|time|nine_key_shuangpin)::/) or (test(/^lattice::/) and not test(/^lattice::offensive::/))))'
ARGS+=(--cargo-profile release)
