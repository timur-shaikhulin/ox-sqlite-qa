# The device SDK of the IoT platform Astarte; keeps properties, sessions and the messages still to send in SQLite (WAL, a writer and several readers)
REPO=astarte-platform/astarte-device-sdk-rust
COMMIT=9430c6e0d6cfd089f9b1d44488042c345fc2ee37
APT="cmake pkg-config"
# (without "tpm" and "bindgen", which need more system libraries)
ARGS=(-p astarte-device-sdk --lib --features derive,encrypted-endpoints,message-hub,vendored)
OLD_API=1
