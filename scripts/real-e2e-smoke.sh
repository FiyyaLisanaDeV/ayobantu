#!/usr/bin/env bash
# =============================================================================
# AyoBantu · Real Live-Stack End-to-End Smoke Suite (PostgreSQL 16 + Redis 7 + ayobantu-server)
#
# Usage:
#   BASE_URL=http://127.0.0.1:18080 \
#   QRIS_WEBHOOK_SECRET=dev-webhook-secret-32-bytes-minimum \
#   bash scripts/real-e2e-smoke.sh
# =============================================================================
set -euo pipefail

BASE_URL="${BASE_URL:-http://127.0.0.1:18080}"
WEBHOOK_SECRET="${QRIS_WEBHOOK_SECRET:-dev-webhook-secret-32-bytes-minimum}"
COMPOSE_FILE="${COMPOSE_FILE:-infra/docker-compose.yml}"

PASS_COUNT=0
FAIL_COUNT=0

pass() {
  PASS_COUNT=$((PASS_COUNT + 1))
  printf "✅ PASS: %s\n" "$1"
}

fail() {
  FAIL_COUNT=$((FAIL_COUNT + 1))
  printf "❌ FAIL: %s\n" "$1" >&2
}

assert_status() {
  local name="$1"
  local expected="$2"
  local actual="$3"
  local body="${4:-}"
  if [ "$actual" = "$expected" ]; then
    pass "$name (HTTP $actual)"
  else
    fail "$name (expected HTTP $expected, got HTTP $actual) :: body=$body"
  fi
}

assert_jq() {
  local name="$1"
  local expr="$2"
  local body="$3"
  if echo "$body" | jq -e "$expr" >/dev/null 2>&1; then
    pass "$name"
  else
    fail "$name (jq '$expr' failed) :: body=$body"
  fi
}

hmac_sign() {
  local ts="$1"
  local body="$2"
  python3 - "$WEBHOOK_SECRET" "$ts" "$body" <<'PY'
import hashlib, hmac, sys
secret, ts, body = sys.argv[1], sys.argv[2], sys.argv[3]
msg = f"{ts}.{body}".encode("utf-8")
print(hmac.new(secret.encode("utf-8"), msg, hashlib.sha256).hexdigest())
PY
}

totp_now() {
  local b32="$1"
  python3 - "$b32" <<'PY'
import base64, hashlib, hmac, struct, sys, time
secret = sys.argv[1].strip().upper()
pad = (-len(secret)) % 8
key = base64.b32decode(secret + ("=" * pad))
counter = int(time.time()) // 30
msg = struct.pack(">Q", counter)
digest = hmac.new(key, msg, hashlib.sha1).digest()
offset = digest[-1] & 0x0F
code = ((digest[offset] & 0x7F) << 24 |
        (digest[offset + 1] & 0xFF) << 16 |
        (digest[offset + 2] & 0xFF) << 8 |
        (digest[offset + 3] & 0xFF)) % 1_000_000
print(f"{code:06d}")
PY
}

http_req() {
  local method="$1"
  local path="$2"
  shift 2
  local tmp
  tmp="$(mktemp)"
  local code
  code="$(curl -sS -o "$tmp" -w "%{http_code}" -X "$method" "${BASE_URL}${path}" "$@")"
  local body
  body="$(cat "$tmp")"
  rm -f "$tmp"
  printf "%s\n%s" "$code" "$body"
}

echo "==================================================================="
echo "AyoBantu Real Live-Stack E2E Smoke Suite -> ${BASE_URL}"
echo "==================================================================="

# -----------------------------------------------------------------------------
# 1. Health & Readiness (Live PG 16 + Redis 7)
# -----------------------------------------------------------------------------
echo "--- [1] Health & Readiness ---"
res="$(http_req GET /healthz)"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "GET /healthz" 200 "$code" "$body"
assert_jq "/healthz status=ok" '.status == "ok"' "$body"

res="$(http_req GET /readyz)"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "GET /readyz" 200 "$code" "$body"
assert_jq "/readyz postgres=ok & redis=ok" '.postgres == "ok" and .redis == "ok"' "$body"

# -----------------------------------------------------------------------------
# 2. Guest-First Public Catalog (No Auth Required)
# -----------------------------------------------------------------------------
echo "--- [2] Guest-First Public Catalog ---"
res="$(http_req GET /api/v1/home)"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "GET /api/v1/home" 200 "$code" "$body"
assert_jq "/home has active slides & programs" '(.slides | length) >= 1 and (.programs | length) >= 1' "$body"

res="$(http_req GET /api/v1/stats)"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "GET /api/v1/stats" 200 "$code" "$body"
assert_jq "/stats has active_hospitals >= 1" '.active_hospitals >= 1' "$body"

res="$(http_req GET /api/v1/hospitals)"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "GET /api/v1/hospitals" 200 "$code" "$body"
assert_jq "/hospitals contains RSUD Abunawas Kendari" '.items | any(.name == "RSUD Abunawas Kendari")' "$body"

res="$(http_req GET /api/v1/programs/bantujaga)"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "GET /api/v1/programs/bantujaga" 200 "$code" "$body"
assert_jq "/programs/bantujaga has Rp30000 package" '.packages | any(.price == 30000)' "$body"

res="$(http_req GET /api/v1/programs/tidak-ada-slug)"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "GET /api/v1/programs/tidak-ada-slug -> 404" 404 "$code" "$body"
assert_jq "404 error code is NOT_FOUND" '.code == "NOT_FOUND"' "$body"

# -----------------------------------------------------------------------------
# 3. Auth Google, /me, Logout & UU PDP Account Deletion
# -----------------------------------------------------------------------------
echo "--- [3] Auth Google, /me, Logout & UU PDP ---"
res="$(http_req POST /api/v1/auth/google -H 'Content-Type: application/json' -d '{"id_token":"invalid-token"}')"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Invalid Google token -> 401" 401 "$code" "$body"
assert_jq "401 error code is UNAUTHENTICATED" '.code == "UNAUTHENTICATED"' "$body"

res="$(http_req POST /api/v1/auth/google -H 'Content-Type: application/json' -d '{"id_token":"mock:dev-google-customer:customer@ayobantu.local:Nasabah Uji"}')"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Customer A Google login -> 200" 200 "$code" "$body"
CUST_A_TOKEN="$(echo "$body" | jq -r '.token')"

res="$(http_req POST /api/v1/auth/google -H 'Content-Type: application/json' -d '{"id_token":"mock:e2e-cust-b:custb@ayobantu.local:Nasabah B"}')"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Customer B auto-register Google login -> 200" 200 "$code" "$body"
CUST_B_TOKEN="$(echo "$body" | jq -r '.token')"

res="$(http_req GET /api/v1/me -H "Authorization: Bearer ${CUST_A_TOKEN}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "GET /api/v1/me (Customer A)" 200 "$code" "$body"
assert_jq "/me role is customer" '.role == "customer"' "$body"

# Throwaway user for logout + DELETE /me UU PDP test
RAND_SUF="$(date +%s)"
res="$(http_req POST /api/v1/auth/google -H 'Content-Type: application/json' -d "{\"id_token\":\"mock:e2e-del-${RAND_SUF}:del-${RAND_SUF}@ayobantu.local:Hapus Akun\"}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
DEL_TOKEN="$(echo "$body" | jq -r '.token')"

res="$(http_req POST /api/v1/auth/logout -H "Authorization: Bearer ${DEL_TOKEN}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "POST /api/v1/auth/logout -> 204" 204 "$code" "$body"

res="$(http_req GET /api/v1/me -H "Authorization: Bearer ${DEL_TOKEN}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Revoked token after logout -> 401" 401 "$code" "$body"

# Re-login throwaway user & test DELETE /api/v1/me
res="$(http_req POST /api/v1/auth/google -H 'Content-Type: application/json' -d "{\"id_token\":\"mock:e2e-del-${RAND_SUF}:del-${RAND_SUF}@ayobantu.local:Hapus Akun\"}")"
DEL_TOKEN="$(echo "$res" | tail -n +2 | jq -r '.token')"
res="$(http_req DELETE /api/v1/me -H "Authorization: Bearer ${DEL_TOKEN}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "DELETE /api/v1/me (UU PDP soft-delete) -> 204" 204 "$code" "$body"

res="$(http_req GET /api/v1/me -H "Authorization: Bearer ${DEL_TOKEN}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Deleted user token rejected -> 401" 401 "$code" "$body"

# -----------------------------------------------------------------------------
# 4. RBAC & 2FA TOTP Enforcement
# -----------------------------------------------------------------------------
echo "--- [4] RBAC & 2FA TOTP Enforcement ---"
res="$(http_req GET /api/v1/admin/hospitals -H "Authorization: Bearer ${CUST_A_TOKEN}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Customer -> /admin/hospitals -> 403 FORBIDDEN" 403 "$code" "$body"
assert_jq "Error code is FORBIDDEN" '.code == "FORBIDDEN"' "$body"

res="$(http_req POST /api/v1/auth/google -H 'Content-Type: application/json' -d '{"id_token":"mock:dev-google-admin:admin@ayobantu.local:Admin AyoBantu"}')"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Admin Google login -> 200" 200 "$code" "$body"
ADMIN_TOKEN="$(echo "$body" | jq -r '.token')"

res="$(http_req GET /api/v1/admin/hospitals -H "Authorization: Bearer ${ADMIN_TOKEN}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Admin without 2FA -> 403 TOTP_REQUIRED" 403 "$code" "$body"
assert_jq "Error code is TOTP_REQUIRED" '.code == "TOTP_REQUIRED"' "$body"

res="$(http_req POST /api/v1/auth/2fa/setup -H "Authorization: Bearer ${ADMIN_TOKEN}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "POST /api/v1/auth/2fa/setup -> 200" 200 "$code" "$body"
TOTP_SECRET="$(echo "$body" | jq -r '.secret')"

res="$(http_req POST /api/v1/auth/2fa/verify -H "Authorization: Bearer ${ADMIN_TOKEN}" -H 'Content-Type: application/json' -d '{"code":"000000"}')"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Wrong 6-digit TOTP -> 400 VALIDATION_ERROR" 400 "$code" "$body"
assert_jq "Wrong TOTP error code is VALIDATION_ERROR" '.code == "VALIDATION_ERROR"' "$body"

VALID_TOTP="$(totp_now "$TOTP_SECRET")"
res="$(http_req POST /api/v1/auth/2fa/verify -H "Authorization: Bearer ${ADMIN_TOKEN}" -H 'Content-Type: application/json' -d "{\"code\":\"${VALID_TOTP}\"}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Valid RFC 6238 TOTP verify -> 200" 200 "$code" "$body"

res="$(http_req GET /api/v1/admin/hospitals -H "Authorization: Bearer ${ADMIN_TOKEN}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Admin after 2FA -> /admin/hospitals -> 200" 200 "$code" "$body"

# -----------------------------------------------------------------------------
# 5. Web SSR /auth/2fa & CSRF Guard
# -----------------------------------------------------------------------------
echo "--- [5] Web SSR /auth/2fa & CSRF Guard ---"
res="$(http_req GET /auth/2fa)"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "GET /auth/2fa without session cookie -> 401" 401 "$code" "$body"

res="$(http_req POST /auth/2fa/setup)"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "POST /auth/2fa/setup without CSRF header -> 403" 403 "$code" "$body"

# -----------------------------------------------------------------------------
# 6. Admin CRUD, Validation & Audit Log
# -----------------------------------------------------------------------------
echo "--- [6] Admin CRUD, Validation & Audit Log ---"
res="$(http_req POST /api/v1/admin/hospitals -H "Authorization: Bearer ${ADMIN_TOKEN}" -H 'Content-Type: application/json' -d '{"name":"RS Uji Invalid","city":"Kendari","address":"Jl. Uji","daily_quota":-5,"is_active":true}')"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Negative daily_quota -> 400 VALIDATION_ERROR" 400 "$code" "$body"
assert_jq "Negative quota code is VALIDATION_ERROR" '.code == "VALIDATION_ERROR"' "$body"

res="$(http_req POST /api/v1/admin/hospitals -H "Authorization: Bearer ${ADMIN_TOKEN}" -H 'Content-Type: application/json' -d '{"name":"RSUD Uji E2E","city":"Kendari","address":"Jl. E2E No. 1","daily_quota":25,"is_active":true}')"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "POST /api/v1/admin/hospitals -> 201" 201 "$code" "$body"
HOSP_NEW_ID="$(echo "$body" | jq -r '.id')"

res="$(http_req DELETE "/api/v1/admin/hospitals/${HOSP_NEW_ID}" -H "Authorization: Bearer ${ADMIN_TOKEN}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "DELETE (soft) /api/v1/admin/hospitals/{id} -> 204" 204 "$code" "$body"

# -----------------------------------------------------------------------------
# 7. Orders: Server-Side Pricing, Idempotency-Key & Anti-IDOR
# -----------------------------------------------------------------------------
echo "--- [7] Orders, Server Pricing, Idempotency & Anti-IDOR ---"
PKG_ID="00000000-0000-4000-8000-000000000201"
HOSP_ID="00000000-0000-4000-8000-000000000401"
IDEM_KEY="e2e-order-${RAND_SUF}"

res="$(http_req POST /api/v1/orders -H "Authorization: Bearer ${CUST_A_TOKEN}" -H 'Content-Type: application/json' -d "{\"package_id\":\"${PKG_ID}\",\"hospital_id\":\"${HOSP_ID}\",\"qty\":2}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "POST /api/v1/orders without Idempotency-Key -> 400" 400 "$code" "$body"

ORDER_PAYLOAD="{\"package_id\":\"${PKG_ID}\",\"hospital_id\":\"${HOSP_ID}\",\"qty\":2,\"is_anonymous\":false,\"recipient_message\":\"Semoga lekas sembuh\"}"
res="$(http_req POST /api/v1/orders -H "Authorization: Bearer ${CUST_A_TOKEN}" -H "Idempotency-Key: ${IDEM_KEY}" -H 'Content-Type: application/json' -d "$ORDER_PAYLOAD")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "POST /api/v1/orders (2x Rp30.000) -> 201" 201 "$code" "$body"
assert_jq "Server computed total=60000 & PENDING_MODERATION" '.total == 60000 and .unit_price == 30000 and .recipient_message_status == "PENDING_MODERATION"' "$body"
ORDER_ID="$(echo "$body" | jq -r '.id')"
ORDER_CODE="$(echo "$body" | jq -r '.code')"

# Idempotent replay (same key + same payload -> 200)
res="$(http_req POST /api/v1/orders -H "Authorization: Bearer ${CUST_A_TOKEN}" -H "Idempotency-Key: ${IDEM_KEY}" -H 'Content-Type: application/json' -d "$ORDER_PAYLOAD")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Idempotent replay same payload -> 200" 200 "$code" "$body"
assert_jq "Replay returns identical order code" ".code == \"${ORDER_CODE}\"" "$body"

# Idempotency conflict (same key + different qty -> 409)
CONFLICT_PAYLOAD="{\"package_id\":\"${PKG_ID}\",\"hospital_id\":\"${HOSP_ID}\",\"qty\":3}"
res="$(http_req POST /api/v1/orders -H "Authorization: Bearer ${CUST_A_TOKEN}" -H "Idempotency-Key: ${IDEM_KEY}" -H 'Content-Type: application/json' -d "$CONFLICT_PAYLOAD")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Idempotency conflict different payload -> 409" 409 "$code" "$body"
assert_jq "Conflict code is IDEMPOTENCY_CONFLICT" '.code == "IDEMPOTENCY_CONFLICT"' "$body"

# Anti-IDOR: Customer B cannot view Customer A's order
res="$(http_req GET "/api/v1/orders/${ORDER_CODE}" -H "Authorization: Bearer ${CUST_B_TOKEN}")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Anti-IDOR Customer B -> Customer A order -> 404" 404 "$code" "$body"
assert_jq "Anti-IDOR code is NOT_FOUND" '.code == "NOT_FOUND"' "$body"

# -----------------------------------------------------------------------------
# 8. QRIS Dual-Format Webhook (+Rp1-999 Additive) & Triage
# -----------------------------------------------------------------------------
echo "--- [8] QRIS Dual-Format Webhook (+Rp137 -> Rp60.137) & Triage ---"
# Ensure clean PENDING payment with additive unique_code=137 -> amount=60137 for ORDER_ID
PAY_REF="E2E-QRIS-${ORDER_CODE}"
docker compose -f "$COMPOSE_FILE" exec -T postgres psql -U ayobantu -d ayobantu -v ON_ERROR_STOP=1 -c "
UPDATE payments SET status = 'EXPIRED' WHERE amount = 60137 AND status = 'PENDING';
INSERT INTO payments (order_id, gateway_ref, method, unique_code, amount, status, expired_at)
VALUES ('${ORDER_ID}', '${PAY_REF}', 'QRIS', 137, 60137, 'PENDING', NOW() + INTERVAL '15 minutes')
ON CONFLICT (gateway_ref) DO NOTHING;
" >/dev/null

NOW_TS="$(date +%s)"
OLD_TS=$((NOW_TS - 600))

# 8a. Invalid HMAC -> 401
BAD_BODY='{"format":"merchant_relay","id":"bad-1","package_name":"com.gojek.gopaymerchant","title":"Pembayaran QRIS diterima","text":"Kamu menerima pembayaran sebesar Rp60.137","post_time":1700000000000}'
res="$(http_req POST /api/v1/webhooks/qris -H 'Content-Type: application/json' -H "X-QRIS-Timestamp: ${NOW_TS}" -H 'X-QRIS-Signature: 0000000000000000000000000000000000000000000000000000000000000000' -d "$BAD_BODY")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Invalid HMAC signature -> 401" 401 "$code" "$body"
assert_jq "Error code is INVALID_WEBHOOK_SIGNATURE" '.code == "INVALID_WEBHOOK_SIGNATURE"' "$body"

# 8b. Expired timestamp -> 401
OLD_SIG="$(hmac_sign "$OLD_TS" "$BAD_BODY")"
res="$(http_req POST /api/v1/webhooks/qris -H 'Content-Type: application/json' -H "X-QRIS-Timestamp: ${OLD_TS}" -H "X-QRIS-Signature: ${OLD_SIG}" -d "$BAD_BODY")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Expired timestamp (>300s) -> 401" 401 "$code" "$body"

# 8c. Promo/non-payment notification -> 200 ignored
PROMO_BODY="{\"format\":\"merchant_relay\",\"id\":\"promo-${NOW_TS}\",\"package_name\":\"com.gojek.gopaymerchant\",\"title\":\"Promo Cashback\",\"text\":\"Dapatkan cashback Rp10.000 hari ini!\",\"post_time\":$((NOW_TS * 1000))}"
PROMO_SIG="$(hmac_sign "$NOW_TS" "$PROMO_BODY")"
res="$(http_req POST /api/v1/webhooks/qris -H 'Content-Type: application/json' -H "X-QRIS-Timestamp: ${NOW_TS}" -H "X-QRIS-Signature: ${PROMO_SIG}" -d "$PROMO_BODY")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Promo notification -> 200 ignored" 200 "$code" "$body"
assert_jq "Promo status=ignored" '.status == "ignored"' "$body"

# 8d. Amount mismatch on structured webhook (60000 != 60137) -> 409 AMOUNT_MISMATCH
MISMATCH_BODY="{\"format\":\"structured_acquirer\",\"event_key\":\"mismatch-${NOW_TS}\",\"gateway_ref\":\"${PAY_REF}\",\"status\":\"PAID\",\"paid_amount\":60000,\"paid_at\":\"2027-01-01T22:30:00Z\",\"rrn\":\"RRN-BAD-1\"}"
MISMATCH_SIG="$(hmac_sign "$NOW_TS" "$MISMATCH_BODY")"
res="$(http_req POST /api/v1/webhooks/qris -H 'Content-Type: application/json' -H "X-QRIS-Timestamp: ${NOW_TS}" -H "X-QRIS-Signature: ${MISMATCH_SIG}" -d "$MISMATCH_BODY")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Structured webhook 60000 != 60137 -> 409 AMOUNT_MISMATCH" 409 "$code" "$body"
assert_jq "Error code is AMOUNT_MISMATCH" '.code == "AMOUNT_MISMATCH"' "$body"

# 8e. Valid GoPay Merchant Relay notification for Rp60.137 -> 200 paid
PAID_EVENT_ID="gopay-paid-${NOW_TS}"
PAID_BODY="{\"format\":\"merchant_relay\",\"id\":\"${PAID_EVENT_ID}\",\"package_name\":\"com.gojek.gopaymerchant\",\"title\":\"Pembayaran QRIS diterima\",\"text\":\"Kamu menerima pembayaran sebesar Rp60.137 lewat QRIS.\",\"post_time\":$((NOW_TS * 1000))}"
PAID_SIG="$(hmac_sign "$NOW_TS" "$PAID_BODY")"
res="$(http_req POST /api/v1/webhooks/qris -H 'Content-Type: application/json' -H "X-QRIS-Timestamp: ${NOW_TS}" -H "X-QRIS-Signature: ${PAID_SIG}" -d "$PAID_BODY")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Valid GoPay Merchant Rp60.137 -> 200 paid" 200 "$code" "$body"
assert_jq "Webhook status=paid & order_code matches" ".status == \"paid\" and .order_code == \"${ORDER_CODE}\"" "$body"

# 8f. Duplicate webhook replay -> 200 duplicate (idempotent)
res="$(http_req POST /api/v1/webhooks/qris -H 'Content-Type: application/json' -H "X-QRIS-Timestamp: ${NOW_TS}" -H "X-QRIS-Signature: ${PAID_SIG}" -d "$PAID_BODY")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Duplicate webhook event_key -> 200 duplicate" 200 "$code" "$body"
assert_jq "Duplicate status=duplicate" '.status == "duplicate"' "$body"

# 8g. Late payment on EXPIRED order -> 200 late_review
LATE_ORDER_RES="$(http_req POST /api/v1/orders -H "Authorization: Bearer ${CUST_A_TOKEN}" -H "Idempotency-Key: e2e-late-${RAND_SUF}" -H 'Content-Type: application/json' -d "{\"package_id\":\"${PKG_ID}\",\"hospital_id\":\"${HOSP_ID}\",\"qty\":1}")"
LATE_ORDER_ID="$(echo "$LATE_ORDER_RES" | tail -n +2 | jq -r '.id')"
LATE_ORDER_CODE="$(echo "$LATE_ORDER_RES" | tail -n +2 | jq -r '.code')"
docker compose -f "$COMPOSE_FILE" exec -T postgres psql -U ayobantu -d ayobantu -v ON_ERROR_STOP=1 -c "
UPDATE orders SET status = 'EXPIRED' WHERE id = '${LATE_ORDER_ID}';
INSERT INTO payments (order_id, gateway_ref, method, unique_code, amount, status, expired_at)
VALUES ('${LATE_ORDER_ID}', 'E2E-LATE-${LATE_ORDER_CODE}', 'QRIS', 245, 30245, 'EXPIRED', NOW() - INTERVAL '5 minutes')
ON CONFLICT (gateway_ref) DO NOTHING;
" >/dev/null
LATE_BODY="{\"format\":\"merchant_relay\",\"id\":\"late-${NOW_TS}\",\"package_name\":\"com.gojek.gopaymerchant\",\"title\":\"Pembayaran QRIS diterima\",\"text\":\"Kamu menerima pembayaran sebesar Rp30.245 lewat QRIS.\",\"post_time\":$((NOW_TS * 1000))}"
LATE_SIG="$(hmac_sign "$NOW_TS" "$LATE_BODY")"
res="$(http_req POST /api/v1/webhooks/qris -H 'Content-Type: application/json' -H "X-QRIS-Timestamp: ${NOW_TS}" -H "X-QRIS-Signature: ${LATE_SIG}" -d "$LATE_BODY")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Late payment on EXPIRED order -> 200 late_review" 200 "$code" "$body"
assert_jq "Late payment status=late_review" '.status == "late_review"' "$body"

# 8h. Unmatched orphan mutation -> 200 unmatched
ORPHAN_BODY="{\"format\":\"merchant_relay\",\"id\":\"orphan-${NOW_TS}\",\"package_name\":\"id.bmri.livinmerchant\",\"title\":\"Pembayaran diterima\",\"text\":\"Pembayaran QRIS sebesar Rp77.777 berhasil diterima.\",\"post_time\":$((NOW_TS * 1000))}"
ORPHAN_SIG="$(hmac_sign "$NOW_TS" "$ORPHAN_BODY")"
res="$(http_req POST /api/v1/webhooks/qris -H 'Content-Type: application/json' -H "X-QRIS-Timestamp: ${NOW_TS}" -H "X-QRIS-Signature: ${ORPHAN_SIG}" -d "$ORPHAN_BODY")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "Unmatched Livin' Merchant Rp77.777 -> 200 unmatched" 200 "$code" "$body"
assert_jq "Orphan status=unmatched" '.status == "unmatched"' "$body"

# -----------------------------------------------------------------------------
# 9. Relay Heartbeat & Redis Verification
# -----------------------------------------------------------------------------
echo "--- [9] Relay Heartbeat & Redis TTL Check ---"
HB_BODY='{"device_id":"cv-merchant-hp-01","listener_connected":true,"battery_pct":92,"app_version":"1.0.0-relay"}'
HB_SIG="$(hmac_sign "$NOW_TS" "$HB_BODY")"
res="$(http_req POST /api/v1/webhooks/qris/heartbeat -H 'Content-Type: application/json' -H "X-QRIS-Timestamp: ${NOW_TS}" -H "X-QRIS-Signature: ${HB_SIG}" -d "$HB_BODY")"
code="$(echo "$res" | head -n1)"; body="$(echo "$res" | tail -n +2)"
assert_status "POST /api/v1/webhooks/qris/heartbeat -> 200" 200 "$code" "$body"
assert_jq "Heartbeat ttl_seconds == 600" '.ttl_seconds == 600 and .listener_connected == true' "$body"

REDIS_TTL="$(docker compose -f "$COMPOSE_FILE" exec -T redis redis-cli TTL ayobantu:qris:relay:heartbeat | tr -d '\r')"
if [ "$REDIS_TTL" -gt 500 ] && [ "$REDIS_TTL" -le 600 ]; then
  pass "Redis key ayobantu:qris:relay:heartbeat exists with TTL=${REDIS_TTL}s"
else
  fail "Unexpected Redis TTL for ayobantu:qris:relay:heartbeat: ${REDIS_TTL}"
fi

echo "==================================================================="
echo "SUMMARY: PASS=${PASS_COUNT} | FAIL=${FAIL_COUNT}"
echo "==================================================================="
if [ "$FAIL_COUNT" -gt 0 ]; then
  exit 1
fi
