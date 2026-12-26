use marketplace_media_handoff::marketplace_handoff::{
    finish_handoff, BuyerUpdate, CompletedPart, SellerAsset, MIN_PART_BYTES,
};

#[test]
fn buyer_update_is_emitted_after_all_parts_arrive() {
    let asset = SellerAsset {
        order_id: "order-9001".into(),
        asset_name: "print-master.tif".into(),
        content_type: "image/tiff".into(),
        bytes: 9 * 1024 * 1024,
    };
    let plan = asset.plan(MIN_PART_BYTES).unwrap();
    let parts = vec![
        CompletedPart {
            part_number: 2,
            etag: "second".into(),
        },
        CompletedPart {
            part_number: 1,
            etag: "first".into(),
        },
    ];

    let handoff = finish_handoff(&asset, &plan, &parts).unwrap();
    assert_eq!(
        handoff.buyer_update,
        BuyerUpdate::ReadyForDownload {
            object_key: "orders/order-9001/seller-assets/print-master.tif".into(),
        }
    );
}
