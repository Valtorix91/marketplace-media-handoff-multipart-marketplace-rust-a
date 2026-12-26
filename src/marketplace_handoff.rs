use std::fmt;

pub const MIN_PART_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SellerAsset {
    pub order_id: String,
    pub asset_name: String,
    pub content_type: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadPlan {
    pub object_key: String,
    pub part_bytes: u64,
    pub part_count: u32,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedPart {
    pub part_number: u32,
    pub etag: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuyerUpdate {
    UploadOpened { part_count: u32 },
    ReadyForDownload { object_key: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderHandoff {
    pub order_id: String,
    pub object_key: String,
    pub buyer_update: BuyerUpdate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandoffError {
    EmptyAsset,
    InvalidName,
    MissingPart(u32),
    DuplicatePart(u32),
}

impl fmt::Display for HandoffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyAsset => write!(f, "asset has no bytes"),
            Self::InvalidName => write!(f, "asset name must be a plain file name"),
            Self::MissingPart(n) => write!(f, "part {n} is missing"),
            Self::DuplicatePart(n) => write!(f, "part {n} appears more than once"),
        }
    }
}

impl std::error::Error for HandoffError {}

impl SellerAsset {
    pub fn plan(&self, requested_part_bytes: u64) -> Result<UploadPlan, HandoffError> {
        if self.bytes == 0 {
            return Err(HandoffError::EmptyAsset);
        }
        if self.asset_name.is_empty()
            || self.asset_name.contains('/')
            || self.asset_name.contains('\\')
            || self.asset_name == "."
            || self.asset_name == ".."
        {
            return Err(HandoffError::InvalidName);
        }

        let part_bytes = requested_part_bytes.max(MIN_PART_BYTES);
        let part_count = self.bytes.div_ceil(part_bytes) as u32;
        let object_key = format!("orders/{}/seller-assets/{}", self.order_id, self.asset_name);
        Ok(UploadPlan {
            idempotency_key: format!("{}:{}:{}", self.order_id, self.asset_name, self.bytes),
            object_key,
            part_bytes,
            part_count,
        })
    }
}

pub fn finish_handoff(
    asset: &SellerAsset,
    plan: &UploadPlan,
    parts: &[CompletedPart],
) -> Result<OrderHandoff, HandoffError> {
    for expected in 1..=plan.part_count {
        let count = parts
            .iter()
            .filter(|part| part.part_number == expected)
            .count();
        match count {
            0 => return Err(HandoffError::MissingPart(expected)),
            1 => {}
            _ => return Err(HandoffError::DuplicatePart(expected)),
        }
    }
    Ok(OrderHandoff {
        order_id: asset.order_id.clone(),
        object_key: plan.object_key.clone(),
        buyer_update: BuyerUpdate::ReadyForDownload {
            object_key: plan.object_key.clone(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_waits_for_every_planned_part() {
        let asset = SellerAsset {
            order_id: "order-42".into(),
            asset_name: "master.mov".into(),
            content_type: "video/quicktime".into(),
            bytes: 11 * 1024 * 1024,
        };
        let plan = asset.plan(MIN_PART_BYTES).unwrap();
        let first_two = vec![
            CompletedPart {
                part_number: 1,
                etag: "etag-1".into(),
            },
            CompletedPart {
                part_number: 2,
                etag: "etag-2".into(),
            },
        ];

        assert_eq!(plan.part_count, 3);
        assert_eq!(
            finish_handoff(&asset, &plan, &first_two),
            Err(HandoffError::MissingPart(3))
        );
    }
}
