#!/usr/bin/env bash
# asinh() and acosh() are infinite for very large numbers and inaccurate near 1 when ox-sqlite is built with Rust 1.93, its oldest supported compiler
exec bash "$(dirname "$0")/../repro.sh" memory 'asinh_acosh_oldest_rustc'
