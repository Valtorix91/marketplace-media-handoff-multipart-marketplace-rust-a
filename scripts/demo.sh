#!/bin/sh
set -eu

: "${INFRAI_API_KEY:?set INFRAI_API_KEY first}"
cargo build --offline --bin media-handoff
output=$(mktemp)
bucket="media-demo-$(date +%s)-$$"
cleanup() {
    status=$?
    trap - EXIT HUP INT TERM
    upload_id=$(sed -n 's/^upload_id=\([^ ]*\).*/\1/p' "$output")
    if [ -n "$upload_id" ]; then
        target/debug/media-handoff abort "$upload_id" || status=1
    fi
    if [ "$(sed -n 's/^bucket_created=//p' "$output")" = "$bucket" ]; then
        target/debug/media-handoff delete-bucket "$bucket" || status=1
    fi
    rm -f "$output"
    exit "$status"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
status=0
target/debug/media-handoff "$bucket" "order-$$" print-master.tif image/tiff 9437184 >"$output" || status=$?
cat "$output"
exit "$status"
