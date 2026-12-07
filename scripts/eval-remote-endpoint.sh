#!/usr/bin/env bash
# =============================================================================
# agent-bench 远程端点自服务评测
#
# 输入：OpenAI 兼容端点 + model id + API key（对方提供）
# 输出：verify.json / tokenizer 指纹 / benchmark 结果 / SUMMARY.md
#
# 用法：
#   ./scripts/eval-remote-endpoint.sh \
#     --base-url https://relay.example/v1 \
#     --model deepseek-v4.1-flash \
#     --api-key env:MY_KEY
#
# 可选：
#   --judge-model M        裁判模型（默认=被测模型，self-judge，会在报告标注）
#   --judge-base-url URL   裁判端点（默认=被测端点）
#   --judge-api-key K      裁判 key（默认=被测 key）
#   --sample-ratio 0.05    抽样比例（默认 0.05 ≈ 88 题）
#   --limit N              总题数上限（覆盖抽样）
#   --concurrency N        并发（默认 8）
#   --out DIR              输出目录（默认 results/remote/<model>-<UTC>）
#   --fast                 跳过 verify 的深度 wrapper 探针（省 ~2-4 分钟）
#   --skip-verify          跳过行为验真
#   --skip-tokenizer       跳过 tokenizer 指纹
#   --protocol P           默认 openai_chat
#
# 退出码：0 成功；2 参数错误；3 预检失败；4 benchmark 失败
# =============================================================================
set -euo pipefail

RED=$'\033[31m'; YEL=$'\033[33m'; GRN=$'\033[32m'; DIM=$'\033[2m'; RST=$'\033[0m'
die() { echo "${RED}error:${RST} $*" >&2; exit "${2:-2}"; }
warn() { echo "${YEL}warn:${RST} $*" >&2; }
info() { echo "${DIM}·${RST} $*"; }

BASE_URL=""; MODEL=""; API_KEY=""; PROTOCOL="openai_chat"
JUDGE_MODEL=""; JUDGE_BASE_URL=""; JUDGE_API_KEY=""
SAMPLE_RATIO="0.05"; LIMIT=""; CONCURRENCY="8"; OUT_DIR=""
FAST=0; SKIP_VERIFY=0; SKIP_TOKENIZER=0; SEED="42"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --base-url) BASE_URL="${2:-}"; shift 2 ;;
    --model) MODEL="${2:-}"; shift 2 ;;
    --api-key) API_KEY="${2:-}"; shift 2 ;;
    --protocol) PROTOCOL="${2:-}"; shift 2 ;;
    --judge-model) JUDGE_MODEL="${2:-}"; shift 2 ;;
    --judge-base-url) JUDGE_BASE_URL="${2:-}"; shift 2 ;;
    --judge-api-key) JUDGE_API_KEY="${2:-}"; shift 2 ;;
    --sample-ratio) SAMPLE_RATIO="${2:-}"; shift 2 ;;
    --limit) LIMIT="${2:-}"; shift 2 ;;
    --concurrency) CONCURRENCY="${2:-}"; shift 2 ;;
    --out) OUT_DIR="${2:-}"; shift 2 ;;
    --seed) SEED="${2:-}"; shift 2 ;;
    --fast) FAST=1; shift ;;
    --skip-verify) SKIP_VERIFY=1; shift ;;
    --skip-tokenizer) SKIP_TOKENIZER=1; shift ;;
    -h|--help) sed -n '2,30p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "未知参数: $1" ;;
  esac
done

[[ -n "$BASE_URL" ]] || die "缺少 --base-url"
[[ -n "$MODEL" ]] || die "缺少 --model"
[[ -n "$API_KEY" ]] || die "缺少 --api-key（可用 env:VAR 引用环境变量）"
BASE_URL="${BASE_URL%/}"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# --- key 只经环境变量传递，避免出现在进程列表/配置里 -------------------------
if [[ "$API_KEY" == env:* ]]; then
  KEY_ENV_NAME="${API_KEY#env:}"
  KEY_VALUE="${!KEY_ENV_NAME:-}"
  [[ -n "$KEY_VALUE" ]] || die "环境变量 $KEY_ENV_NAME 未设置" 3
  KEY_REF="$API_KEY"
else
  KEY_VALUE="$API_KEY"
  export AB_REMOTE_KEY="$API_KEY"
  KEY_REF="env:AB_REMOTE_KEY"
fi

if [[ -z "$JUDGE_MODEL" ]]; then JUDGE_MODEL="$MODEL"; fi
JUDGE_BASE_URL="${JUDGE_BASE_URL:-$BASE_URL}"
if [[ -z "$JUDGE_API_KEY" ]]; then JUDGE_API_KEY="$KEY_REF"; fi
if [[ "$JUDGE_MODEL" == "$MODEL" && "$JUDGE_BASE_URL" == "$BASE_URL" ]]; then
  SELF_JUDGE=1
else
  SELF_JUDGE=0
fi

SLUG="$(echo "$MODEL" | tr -c 'A-Za-z0-9._-' '-' | sed 's/-*$//')"
TS="$(date -u +%Y%m%d_%H%M%S)"
OUT_DIR="${OUT_DIR:-results/remote/${SLUG}-${TS}}"
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
CONFIG="$OUT_DIR/eval_config.generated.toml"
BENCH_DIR="$OUT_DIR/benchmark"
mkdir -p "$BENCH_DIR"

echo "== agent-bench remote evaluation =="
echo "  endpoint : $BASE_URL"
echo "  model    : $MODEL"
echo "  judge    : $JUDGE_MODEL (self_judge=$SELF_JUDGE)"
echo "  output   : $OUT_DIR"

# --- 1) 预检 ---------------------------------------------------------------
info "preflight: binary / sandbox / endpoint"
BIN="target/release/agent-bench"
NEEDS_BUILD=0
if [[ ! -x "$BIN" ]]; then
  NEEDS_BUILD=1
elif [[ -n "$(find crates -name '*.rs' -newer "$BIN" -print -quit)" ]]; then
  NEEDS_BUILD=1
fi
if [[ "$NEEDS_BUILD" -eq 1 ]]; then
  info "构建 release binary（首次 3-6 分钟）..."
  cargo build --release --bin agent-bench
fi

if command -v bwrap >/dev/null 2>&1; then
  if ! bwrap --die-with-parent --unshare-all --ro-bind / / -- /bin/true >/dev/null 2>&1; then
    warn "bwrap 存在但无法创建 user namespace；code_execution 用例会失败（fail-closed）"
    warn "Ubuntu 24.04: sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0"
  fi
else
  warn "未安装 bwrap：HumanEval/MBPP 等代码执行题会按沙箱错误处理（不计入模型能力）"
fi

# 连通性：优先 /models，失败再用 1-token chat
code="$(curl -s -o /dev/null -w '%{http_code}' -m 20 -H "Authorization: Bearer $KEY_VALUE" "$BASE_URL/models" || true)"
if [[ "$code" != "200" ]]; then
  chat_code="$(curl -s -o "$OUT_DIR/preflight_chat.json" -w '%{http_code}' -m 60 \
    -H "Authorization: Bearer $KEY_VALUE" \
    -H "Content-Type: application/json" -H "User-Agent: agent-bench/0.1" \
    -d "{\"model\":\"$MODEL\",\"messages\":[{\"role\":\"user\",\"content\":\"ping\"}],\"max_tokens\":4}" \
    "$BASE_URL/chat/completions" || true)"
  [[ "$chat_code" == "200" ]] || die "端点不可用（/models=$code, /chat/completions=$chat_code）；检查 base_url / key / model id" 3
fi
info "endpoint OK"

# --- 2) 生成配置（不含明文 key） -------------------------------------------
info "write generated config: $CONFIG"
cat > "$CONFIG" <<TOML
# 由 scripts/eval-remote-endpoint.sh 生成；不包含明文密钥
[benchmark]
concurrency = ${CONCURRENCY}
case_timeout_scale = 2.0
output_dir = "${BENCH_DIR}"
save_json = true
save_markdown = true
save_html = true

[judge]
id = "remote-judge"
protocol = "${PROTOCOL}"
provider = "remote"
model_name = "${JUDGE_MODEL}"
base_url = "${JUDGE_BASE_URL}"
api_key = "${JUDGE_API_KEY}"
temperature = 0.0
max_tokens = 2048
request_timeout_s = 300

[[models]]
id = "remote-${SLUG}"
protocol = "${PROTOCOL}"
provider = "remote"
model_name = "${MODEL}"
base_url = "${BASE_URL}"
api_key = "${KEY_REF}"
reasoning_effort = "high"
temperature = 0.0
max_tokens = 8192
request_timeout_s = 600
sse_idle_timeout_s = 180
max_tokens_ceiling = 16384
price_per_input_million = 0.0
price_per_output_million = 0.0
TOML

# --- 3) 数据集校验 ----------------------------------------------------------
info "validate datasets"
"$BIN" validate datasets > "$OUT_DIR/validate.log" 2>&1 || die "数据集校验失败，见 $OUT_DIR/validate.log" 3

# --- 4) 行为验真 ------------------------------------------------------------
if [[ "$SKIP_VERIFY" -eq 0 ]]; then
  info "verify probes"
  VERIFY_ARGS=(verify -c "$CONFIG" -m "remote-${SLUG}" -t "$MODEL"
               --base-url "$BASE_URL" --api-key "$KEY_REF" --json)
  [[ "$FAST" -eq 1 ]] && VERIFY_ARGS+=(--no-deep-wrapper-probe)
  if ! "$BIN" "${VERIFY_ARGS[@]}" > "$OUT_DIR/verify.json" 2> "$OUT_DIR/verify.log"; then
    warn "verify 返回非 0（可能是探针失败，不是脚本失败）；继续 benchmark"
  fi
fi

# --- 5) tokenizer 指纹 ------------------------------------------------------
if [[ "$SKIP_TOKENIZER" -eq 0 ]]; then
  PY=""
  for c in /usr/bin/python3 python3; do
    if command -v "$c" >/dev/null 2>&1 && "$c" -c "import tiktoken" >/dev/null 2>&1; then PY="$c"; break; fi
  done
  if [[ -z "$PY" ]]; then
    warn "python3/tiktoken 不可用，跳过 tokenizer 指纹（不影响 benchmark）"
  else
    info "tokenizer fingerprint (live)"
    if ! "$PY" tools/tokenizer_compare.py --live --base-url "$BASE_URL" --model "$MODEL" \
         --api-key "$KEY_REF" --out "$OUT_DIR/tokenizer" > "$OUT_DIR/tokenizer.log" 2>&1; then
      warn "tokenizer 指纹失败（见 $OUT_DIR/tokenizer.log）"
    fi
  fi
fi

# --- 6) benchmark -----------------------------------------------------------
info "benchmark run"
RUN_ARGS=(run -c "$CONFIG")
if [[ -n "$LIMIT" ]]; then RUN_ARGS+=(--limit "$LIMIT"); else RUN_ARGS+=(--sample-ratio "$SAMPLE_RATIO" --seed "$SEED"); fi
if ! "$BIN" "${RUN_ARGS[@]}" > "$OUT_DIR/run.log" 2>&1; then
  die "benchmark 失败，见 $OUT_DIR/run.log" 4
fi

# --- 7) 汇总 ----------------------------------------------------------------
info "summarize"
"${PY:-python3}" - "$OUT_DIR" "$MODEL" "$BASE_URL" "$SELF_JUDGE" <<'PY'
import glob, json, os, sys

out_dir, model, base_url, self_judge = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4] == "1"
res = sorted(glob.glob(os.path.join(out_dir, "benchmark", "eval_results_*.json")))
summary = {"model": model, "endpoint": base_url, "self_judge": self_judge}
if res:
    d = json.load(open(res[-1], encoding="utf-8"))
    m = d[0] if isinstance(d, list) else d
    summary.update({
        "total_cases": m.get("total_cases"),
        "passed": m.get("passed_cases"),
        "errored": m.get("errored_cases"),
        "valid_cases": m.get("valid_cases"),
        "valid_accuracy": m.get("valid_accuracy"),
        "coverage": m.get("coverage"),
        "overall_accuracy": m.get("overall_accuracy"),
        "avg_latency_ms": m.get("avg_latency_ms"),
        "result_file": os.path.relpath(res[-1], out_dir),
    })
v = os.path.join(out_dir, "verify.json")
if os.path.exists(v) and os.path.getsize(v) > 2:
    try:
        d = json.load(open(v, encoding="utf-8"))
        summary["verify"] = {
            "score": d.get("authenticity_score"),
            "grade": d.get("verdict_grade"),
            "risk_tags": d.get("risk_tags", []),
        }
    except Exception:
        pass
tok = glob.glob(os.path.join(out_dir, "tokenizer", "tokenizer_live_*.json"))
if tok:
    try:
        d = json.load(open(tok[-1], encoding="utf-8"))
        summary["tokenizer"] = {"verdict": d.get("verdict"), "best": d.get("best_candidate")}
    except Exception:
        pass

json.dump(summary, open(os.path.join(out_dir, "summary.json"), "w", encoding="utf-8"),
          ensure_ascii=False, indent=2)

pct = lambda x: "n/a" if x is None else f"{x*100:.1f}%"
lines = [
    f"# 远程端点评测汇总：`{model}`",
    "",
    f"- endpoint: `{base_url}`",
    f"- self-judge: **{self_judge}**" + ("（裁判=被测模型，分数有自偏好风险）" if self_judge else ""),
    "",
    "## Benchmark",
    "",
    "| 指标 | 值 |",
    "|---|---|",
    f"| 总题数 | {summary.get('total_cases')} |",
    f"| 通过 | {summary.get('passed')} |",
    f"| 基础设施错误 | {summary.get('errored')} |",
    f"| 未评测（排除后） | {summary.get('valid_cases')} |",
    f"| **Valid Acc** | **{pct(summary.get('valid_accuracy'))}** |",
    f"| Coverage | {pct(summary.get('coverage'))} |",
    f"| Overall Acc（含错误为失败） | {pct(summary.get('overall_accuracy'))} |",
    "",
    "> 对外引用必须同时给 Valid Acc 与 Coverage；sample-ratio 抽样不是官方分数。",
]
if "verify" in summary:
    lines += ["", "## 行为验真", "",
              f"- score: **{summary['verify']['score']}**",
              f"- grade: **{summary['verify']['grade']}**",
              f"- risks: {', '.join(summary['verify']['risk_tags']) or '—'}"]
if "tokenizer" in summary:
    lines += ["", "## Tokenizer 指纹", "", f"- `{summary['tokenizer']['verdict']}`"]
lines += ["", "## 产物", "",
          "- `verify.json`（如启用）", "- `tokenizer/`（如启用）",
          "- `benchmark/`（JSON / Markdown / HTML）", "- `run.log`", ""]
open(os.path.join(out_dir, "SUMMARY.md"), "w", encoding="utf-8").write("\n".join(lines) + "\n")
print("\n".join(lines))
PY

echo
echo "${GRN}done.${RST} $OUT_DIR/SUMMARY.md"
