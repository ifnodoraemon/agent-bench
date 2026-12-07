#!/usr/bin/env bash
# Sample cumulative bytes_received per stable TCP connection of PID for N seconds.
PID="${1:-3885487}"; DUR="${2:-180}"; STEP=10
declare -A prev
total_delta=0
end=$(( $(date +%s) + DUR ))
while [ "$(date +%s)" -lt "$end" ]; do
  ts=$(date '+%T')
  # map: local_port -> bytes_received
  cur=$(ss -tinp -e 2>/dev/null | awk -v pid="$PID" '
    /pid=/ { match($0,/pid=([0-9]+)/,m); if (m[1]==pid) { split($4,a,":"); port=a[2]; want=1; next } }
    want && /bytes_received:/ { match($0,/bytes_received:([0-9]+)/,b); print port, b[1]; want=0 }
  ' 2>/dev/null)
  delta=0; n=0; live=0
  while read -r port br; do
    [ -z "$port" ] && continue
    live=$((live+1))
    if [ -n "${prev[$port]}" ]; then
      d=$(( br - prev[$port] )); [ "$d" -gt 0 ] && delta=$((delta+d)); n=$((n+1))
    fi
    prev[$port]=$br
  done <<< "$cur"
  total_delta=$((total_delta+delta))
  echo "$ts live_conns=$live stable=$n delta_bytes=$delta cumulative=$total_delta"
  sleep $STEP
done
echo "AVG_BYTES_PER_SEC=$(( total_delta / DUR ))"
