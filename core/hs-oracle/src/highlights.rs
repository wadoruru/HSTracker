//! 导出格式见 GoldenOracleExportTests.highlights。先规范化占位卡 ID，再按 ID 和颜色去重排序。
use crate::project::oracle_card_id;
use hs_engine::GameState;
use hs_model::{PlayerTrackerView, Side, Zone};
use hs_rules::predicates::{Color, Predicates};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleHighlight {
    source_card_id: String,
    matches: Vec<Match>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Match {
    card_id: String,
    color: OracleColor,
}

// 顺序同导出器按颜色英文名排序。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
enum OracleColor {
    Green,
    Orange,
    Teal,
}

pub(crate) fn project_highlights(
    st: &GameState,
    player: &PlayerTrackerView,
) -> Vec<OracleHighlight> {
    let hand = st.side_in_zone(Side::Player, Zone::Hand).map(|e| &e.card);
    let played: Vec<_> = st
        .player
        .cards_played_this_match
        .iter()
        .filter_map(|&id| st.entities.get(id).map(|e| &e.card))
        .collect();
    Predicates::registered()
        .highlights(player, hand, &played)
        .into_iter()
        .map(|h| {
            let mut matches: Vec<_> = h
                .matches
                .into_iter()
                .map(|(card, color)| Match {
                    card_id: oracle_card_id(card),
                    color: match color {
                        Color::Teal => OracleColor::Teal,
                        Color::Orange => OracleColor::Orange,
                        Color::Green => OracleColor::Green,
                    },
                })
                .collect();
            matches.sort_unstable();
            matches.dedup();
            OracleHighlight {
                source_card_id: h.source.to_owned(),
                matches,
            }
        })
        .collect()
}
