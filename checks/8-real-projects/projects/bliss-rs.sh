# Song analysis for playlists by similarity; the feature library keeps songs and their features in SQLite
REPO=Polochon-street/bliss-rs
COMMIT=61c1eff2f40e9395616e415a38b995be0fb3e2ed
APT="clang libclang-dev pkg-config yasm libavutil-dev libavcodec-dev libavformat-dev libavfilter-dev libavdevice-dev libswresample-dev libswscale-dev ffmpeg"
ARGS=(--lib --features library)
# The other modules decode and analyse songs, without SQLite
FILTER='test(/^library::/)'
OLD_API=1
