#!/usr/bin/env bash
# ox-rusqlite: a write is run twice when the reader it waits for has the file attached, or open through a hard link (rollback journal)
exec bash "$(dirname "$0")/../repro.sh" shm 'once_insert_refused|once_insert_waits|once_update_refused|once_trigger_refused|once_batch_refused|once_cached_statement_refused|once_attached_writer_refused|once_two_attached_refused|once_hard_link_refused|once_exclusive_mode_refused|once_second_file_refused'
