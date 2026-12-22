#!/usr/bin/env bash
# ox-rusqlite: InterruptHandle::interrupt() between two rows is ignored: the next row is still returned and a short query finishes without an error
exec bash "$(dirname "$0")/../repro.sh" api 'interrupt_between_steps'
