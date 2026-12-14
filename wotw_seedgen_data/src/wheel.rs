use serde_repr::{Deserialize_repr, Serialize_repr};
use strum::Display;
use utoipa::ToSchema;
use wotw_seedgen_derive::{FromStr, VariantArray};

/// Positioning in a weapon wheel like menu
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Deserialize_repr,
    Serialize_repr,
    ToSchema,
    Display,
    FromStr,
    VariantArray,
)]
#[repr(u8)]
pub enum WheelItemPosition {
    Top = 0,
    TopRight = 1,
    RightTop = 2,
    Right = 3,
    RightBottom = 4,
    BottomRight = 5,
    Bottom = 6,
    BottomLeft = 7,
    LeftBottom = 8,
    Left = 9,
    LeftTop = 10,
    TopLeft = 11,
}
