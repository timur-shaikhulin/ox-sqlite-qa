#!/usr/bin/env bash
# ox-rusqlite: after get_interrupt_handle(), executing a statement is 32 times slower than in rusqlite when 300 other statements are prepared
exec bash "$(dirname "$0")/../repro.sh" speed 'interrupt_handle'
