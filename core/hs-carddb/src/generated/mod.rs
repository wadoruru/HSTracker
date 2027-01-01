// 由 `scripts/build-rust.sh xtask sync-cards` 生成，勿手改；`xtask sync-cards --check` 校验新鲜度。

#[rustfmt::skip]
pub mod cards;
#[rustfmt::skip]
pub mod enums;

/// 生成时的客户端 build。
pub(crate) const BUILD: u32 = 258741;
/// 卡牌数。
pub(crate) const CARD_COUNT: u32 = 23438;
/// 生成时 `CardDefs.bin` 的 sha256。
pub(crate) const CARD_DEFS_SHA256: &str =
    "02eaefeb00e0ca82b7f9adb14a43c99464f0591015e02d7126d41478d3ad90f5";
