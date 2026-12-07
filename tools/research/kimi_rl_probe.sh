#!/usr/bin/env bash
# Rate-limit sanity probe: N parallel short requests, record HTTP code + latency + finish_reason
KEY="$KIMI_K3_API_KEY"
N="${1:-8}"
URL="https://api-token.linkhyperion.cn/v1/chat/completions"
tmp=$(mktemp -d)
for i in $(seq 1 "$N"); do
  (
    t0=$(date +%s.%N)
    code=$(curl -sS -o "$tmp/body_$i.json" -w '%{http_code}' --max-time 180 \
      -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' \
      -d "{\"model\":\"kimi-k3\",\"messages\":[{\"role\":\"user\",\"content\":\"Reply with exactly: OK $i\"}],\"max_tokens\":64,\"temperature\":0}" \
      "$URL")
    t1=$(date +%s.%N)
    lat=$(echo "$t1 - $t0" | bc)
    fr=$(python3 -c "import json,sys;d=json.load(open('$tmp/body_$i.json'));print(d['choices'][0].get('finish_reason'),d.get('usage',{}).get('completion_tokens'))" 2>/dev/null || echo parse_err)
    echo "req=$i code=$code lat=${lat}s finish/tokens=$fr"
  ) &
done
wait
echo "--- bodies ---"
for i in $(seq 1 "$N"); do echo "== $i =="; head -c 400 "$tmp/body_$i.json"; echo; done
rm -rf "$tmp"
