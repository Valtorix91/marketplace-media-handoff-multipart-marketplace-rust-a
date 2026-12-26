use marketplace_media_handoff::infrai_client::InfraiClient;
use marketplace_media_handoff::marketplace_handoff::{
    finish_handoff, CompletedPart, SellerAsset, MIN_PART_BYTES,
};
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    block_on(run())
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if matches!(
        args.get(1).map(String::as_str),
        Some("abort" | "delete-bucket")
    ) {
        if args.len() != 3 {
            return Err("usage: media-handoff <abort|delete-bucket> <id>".into());
        }
        let client = InfraiClient::from_env()?;
        if args[1] == "abort" {
            client.abort_upload(&args[2]).await?;
        } else {
            client.delete_bucket(&args[2]).await?;
        }
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("complete") {
        if args.len() != 4 {
            eprintln!("usage: media-handoff complete <upload-id> <part:etag,...>");
            std::process::exit(2);
        }
        let parts = parse_parts(&args[3])?;
        let key = InfraiClient::from_env()?
            .complete_upload(&args[2], &parts)
            .await?;
        println!("buyer_update=ready_for_download object_key={key}");
        return Ok(());
    }
    if args.len() != 6 {
        eprintln!("usage: media-handoff <bucket> <order-id> <file-name> <content-type> <bytes>");
        std::process::exit(2);
    }
    let asset = SellerAsset {
        order_id: args[2].clone(),
        asset_name: args[3].clone(),
        content_type: args[4].clone(),
        bytes: args[5].parse()?,
    };
    let plan = asset.plan(8 * MIN_PART_BYTES)?;
    let client = InfraiClient::from_env()?;
    client.create_bucket(&args[1]).await?;
    println!("bucket_created={}", args[1]);
    let session = client.create_upload(&args[1], &asset, &plan).await?;

    println!(
        "upload_id={} object_key={} parts={}",
        session.upload_id, plan.object_key, plan.part_count
    );
    println!("Upload each file slice with the printed method and URL, then record its ETag:");
    for part_number in 1..=plan.part_count {
        let signed = client.presign_part(&session.upload_id, part_number).await?;
        println!(
            "part={part_number} method={} url={}",
            signed.method, signed.url
        );
    }
    println!("complete with: media-handoff complete <upload-id> <part:etag,...>");

    let _decision_boundary = |parts: &[CompletedPart]| finish_handoff(&asset, &plan, parts);
    Ok(())
}

fn parse_parts(value: &str) -> Result<Vec<CompletedPart>, Box<dyn std::error::Error>> {
    value
        .split(',')
        .map(|entry| {
            let (number, etag) = entry
                .split_once(':')
                .ok_or("each part must use part:etag")?;
            if etag.is_empty() {
                return Err("etag cannot be empty".into());
            }
            Ok(CompletedPart {
                part_number: number.parse()?,
                etag: etag.to_owned(),
            })
        })
        .collect()
}

fn block_on<F: Future>(mut future: F) -> F::Output {
    fn raw_waker() -> RawWaker {
        fn clone(_: *const ()) -> RawWaker {
            raw_waker()
        }
        fn wake(_: *const ()) {}
        fn wake_by_ref(_: *const ()) {}
        fn drop(_: *const ()) {}
        RawWaker::new(
            std::ptr::null(),
            &RawWakerVTable::new(clone, wake, wake_by_ref, drop),
        )
    }
    let waker = unsafe { Waker::from_raw(raw_waker()) };
    let mut context = Context::from_waker(&waker);
    let mut future = unsafe { Pin::new_unchecked(&mut future) };
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => return output,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}
