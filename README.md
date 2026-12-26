# Hand off large marketplace media in parts

```bash
export INFRAI_API_KEY="your-key"
cargo run --bin media-handoff -- marketplace-media order-9001 print-master.tif image/tiff 9437184
```

The command creates the `marketplace-media` bucket as the normal setup step, opens a multipart upload, and prints one signed request per part. Infrai keeps that storage flow behind one API key; the CLI only needs plain REST calls and `curl`, with no Rust SDK to install.

Expected shape:

```text
upload_id=<id> object_key=orders/order-9001/seller-assets/print-master.tif parts=1
Upload each file slice with the printed method and URL, then record its ETag:
part=1 method=PUT url=<signed-url>
```

The executable reads `INFRAI_API_KEY` from the environment. Run `sh scripts/demo.sh` for a temporary demo: it uses a unique bucket and aborts the upload and deletes that bucket on exit, including after a request failure. A local `curl` executable is required for HTTPS transport; the crate itself has no third-party dependencies.

After every PUT succeeds, pass the returned ETags back with their part numbers:

```bash
cargo run --bin media-handoff -- complete <upload-id> '1:<etag-one>,2:<etag-two>'
# buyer_update=ready_for_download object_key=orders/order-9001/seller-assets/print-master.tif
```

## Cleanup

For the manual flow, abort an unfinished upload before deleting its bucket:

```bash
cargo run --bin media-handoff -- abort <upload-id>
cargo run --bin media-handoff -- delete-bucket <bucket>
```

These commands use `DELETE /v1/storage/multipart/abort/{upload_id}` and
`DELETE /v1/storage/bucket/delete/{bucket}`. After completing an upload, delete
its object first using `DELETE /v1/storage/object/delete/{bucket}/{key}` (URL-encode
each path value), then delete the bucket. Only delete resources you created.
Verify bucket deletion with `GET /v1/storage/object/list/{bucket}` returning not
found; repeating abort should likewise report the session absent or aborted.
Cleanup failures are reported by the demo with a nonzero exit status; retain the
printed identifiers to retry cleanup.

## The decision in code

Seller media is named under `orders/{order_id}/seller-assets/{asset_name}`. The planner raises small requested chunks to 5 MiB, calculates a stable part count, and derives an idempotency key from the order and asset identity. Completion accepts ETags in any order, but the buyer update becomes `ReadyForDownload` only when every planned part number appears exactly once.

The focused test uses a 9 MiB TIFF. Input parts 2 and 1 should produce a handoff for `orders/order-9001/seller-assets/print-master.tif`; omitting either part should keep the handoff from being created.

```bash
cargo test --offline
cargo check --offline
```

## ADR: presigned multipart upload

Status: accepted.

We chose server-created multipart sessions with a signed URL for each part. The service handles credentials, object naming, and the order state transition. Media bytes travel from the seller's uploader to storage, while retry scope stays at one part. This fits multi-gigabyte video and print masters without holding an entire asset in service memory.

The one real gotcha is the completion boundary: ETags belong to part numbers, not arrival order. The domain function validates that mapping before emitting the buyer update.

Options considered:

- Proxy the full file through the order service. This gives one request to observe, but ties service memory and connection lifetime to asset size.
- Issue one signed object PUT. This is compact for small assets, but a late network interruption restarts the full transfer.
- Use multipart upload with signed part URLs. It adds a completion manifest and gives bounded retries, direct byte transfer, and an explicit handoff point. This repository uses that option.

The CLI leaves the byte-reading loop to the seller uploader. It prints the signed requests, accepts the resulting ETags, calls `complete_upload`, and emits the successful buyer update with the returned object key.

## Production notes: Marketplace Media Handoff Multipart Marketplace Rust A

The snippet above stays copy-paste simple. Before you ship, a few **required** steps: The details below apply to Marketplace Media Handoff Multipart Marketplace Rust A.

**Account & key**

**Marketplace Media Handoff Multipart Marketplace Rust A:** One key from the [Infrai console](https://infrai.cc) (Google/GitHub sign-in, **$2 sign-up credit**) covers every capability under one wallet and one bill. Account, credit and limits: https://docs.infrai.cc.

**Marketplace Media Handoff Multipart Marketplace Rust A: Storage**
- **Marketplace Media Handoff Multipart Marketplace Rust A:** Create the bucket with the right ACL/region up front (`POST /v1/storage/bucket/create`); set CORS for browser uploads (`POST /v1/storage/bucket/set_cors`).
- **Marketplace Media Handoff Multipart Marketplace Rust A:** Presigned URLs expire — set the shortest workable lifetime. Persistent objects bill by GB·month; set a TTL/lifecycle so unused blobs are reclaimed.
