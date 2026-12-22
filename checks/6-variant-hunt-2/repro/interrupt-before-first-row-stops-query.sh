#!/usr/bin/env bash
# ox-rusqlite: InterruptHandle::interrupt() while no statement is running makes a query whose first row was not read yet fail with OperationInterrupted
exec bash "$(dirname "$0")/../repro.sh" api 'interrupt_before_first_step'
