#!/usr/bin/env bash
# what a crash writes to the disk, and how long a neighbour's fsync takes meanwhile
grep -v "^#" /etc/systemd/coredump.conf; systemctl --version | head -1; findmnt -T /var/lib/systemd/coredump; findmnt -T /tmp
cat >/tmp/fsync.py <<'P'
import os,time,sys
f=os.open('/tmp/fsync.dat',os.O_CREAT|os.O_RDWR); end=time.time()+float(sys.argv[1]); w=[]
while time.time()<end:
    t=time.time(); os.pwrite(f,b'x'*4096,0); os.fsync(f); w.append(time.time()-t); time.sleep(.02)
w.sort(); print(f"fsync: {len(w)} calls, median {w[len(w)//2]*1000:.1f} ms, longest {w[-1]*1000:.0f} ms")
P
written() { awk '$3 ~ /^(sd[a-z]|nvme[0-9]+n[0-9]+|vd[a-z])$/ {s+=$10} END {printf "%d", s*512/1048576}' /proc/diskstats; }
sed -i 's/rm -rf "$work"/cp "$work"\/target-ox\/release\/probe \/tmp\/probe-ox; cp "$work"\/target-orig\/release\/probe \/tmp\/probe-orig; &/' "$(dirname "$0")/probe.sh"
bash "$(dirname "$0")/probe.sh" abort_core_dump.rs modern_sqlite >/dev/null
cd /tmp; sync; echo "quiet: $(python3 -I /tmp/fsync.py 3)"
for e in orig ox; do for w in "1 database" "3 databases"; do
  sync; a=$(written); t=$(date +%s%N); python3 -I /tmp/fsync.py $([ $e = ox ] && echo 9 || echo 1) >/tmp/f.txt & p=$!
  /tmp/probe-$e "$w"; t2=$(date +%s%N); wait $p; sync; b=$(written)
  echo "$e, $w: crash took $(( (t2-t)/1000000 )) ms, $((b-a)) MB written to the disk; $(cat /tmp/f.txt)"
done; done
exit 0
