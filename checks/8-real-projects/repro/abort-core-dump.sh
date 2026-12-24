#!/usr/bin/env bash
cat /proc/sys/kernel/core_pattern; . /etc/os-release; echo "$PRETTY_NAME"
bash "$(dirname "$0")/probe.sh" abort_core_dump.rs modern_sqlite; rc=$?
cat /tmp/times.txt; sudo ls -ls /var/lib/systemd/coredump | tail; cat /etc/systemd/coredump.conf | grep -v "^#"
sudo journalctl -t systemd-coredump --no-pager 2>/dev/null | grep -v "^ \|Module" | cut -c1-200 | tail -20
echo "-- to a file"; old=$(cat /proc/sys/kernel/core_pattern); mkdir -p /tmp/cores; chmod 777 /tmp/cores; rm /tmp/times.txt
echo "/tmp/cores/core.%p" | sudo tee /proc/sys/kernel/core_pattern; ulimit -c unlimited
bash "$(dirname "$0")/probe.sh" abort_core_dump.rs modern_sqlite; cat /tmp/times.txt; ls -ls /tmp/cores | tail -20; echo "$old" | sudo tee /proc/sys/kernel/core_pattern
exit 0
