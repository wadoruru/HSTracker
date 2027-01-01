//! [`project_related_cards`]：`hs_rules::related::RelatedCards` → Oracle `related_cards` 的 JSON 写法
//!   （`GoldenOracleExportTests.swift` `relatedEntry` / `relatedCards`）。
use hs_rules::related::{RelatedCards, RelatedEntry, RelatedSource};
use serde_json::{Map, Value};

use crate::project::oracle_card_id;

fn side_name(side: hs_model::Side) -> &'static str {
    match side {
        hs_model::Side::Player => "player",
        hs_model::Side::Opponent => "opponent",
    }
}

fn entry_json(e: &RelatedEntry) -> (Value, (String, String, String)) {
    let ids: Vec<String> = e.related.iter().map(oracle_card_id).collect();
    let mut sorted = ids.clone();
    sorted.sort();
    let card_id = oracle_card_id(&e.card);
    let effect_card_id = oracle_card_id(&e.effect_card);
    let mut m = Map::new();
    if let Some(id) = e.entity_id {
        m.insert("entity_id".into(), id.into());
    }
    m.insert("side".into(), side_name(e.side).into());
    match e.source {
        RelatedSource::Hand => {
            m.insert("source".into(), "hand".into());
        }
        RelatedSource::Objective => {
            m.insert("source".into(), "objective".into());
        }
        RelatedSource::TrackerRow => {}
    }
    m.insert("card_id".into(), card_id.clone().into());
    m.insert("effect_card_id".into(), effect_card_id.clone().into());
    m.insert("related_card_ids".into(), ids.into());
    m.insert("related_card_ids_sorted".into(), sorted.into());
    m.insert("pool_stats".into(), pool_stats_json(e.pool_stats.as_ref()));
    // 关键词百分比依赖 HSReplay 数据，离线恒为 null；大卡池提示只有统计卡才有。
    m.insert("summary".into(), Value::Null);
    m.insert(
        "has_large_pool".into(),
        (e.pool_stats.as_ref().is_some_and(|v| v.is_large())).into(),
    );
    (
        Value::Object(m),
        (side_name(e.side).to_owned(), card_id, effect_card_id),
    )
}

fn bars_json(bars: &[hs_rules::pool_stats::StatBar]) -> Value {
    bars.iter()
        .map(|b| {
            serde_json::json!({
                "label": b.label, "count": b.count, "max_count": b.max_count, "is_median": b.is_median
            })
        })
        .collect()
}

fn pool_stats_json(s: Option<&hs_rules::related::PoolSummary>) -> Value {
    use hs_rules::related::PoolSummary;
    let s = match s {
        None => return Value::Null,
        Some(PoolSummary::Cards { stats, .. }) => stats,
        Some(PoolSummary::NoTargets { has_minions, .. }) => {
            let body = has_minions.then_some("—");
            let bars = has_minions.then_some(Vec::<Value>::new());
            return serde_json::json!({"median_cost_x10":"—","median_attack_x10":body,"median_health_x10":body,
                "cost_bars":[],"attack_bars":bars,"health_bars":bars});
        }
    };
    serde_json::json!({
        "median_cost_x10": s.median_cost_x10,
        "median_attack_x10": s.median_attack_x10,
        "median_health_x10": s.median_health_x10,
        "cost_bars": bars_json(&s.cost_bars),
        "attack_bars": s.attack_bars.as_deref().map(bars_json),
        "health_bars": s.health_bars.as_deref().map(bars_json),
    })
}

/// Oracle `related_cards`：`by_entity` 按实体 id、`by_tracker_row` 按 `(side, card_id, effect_card_id)` 排序。
pub fn project_related_cards(r: &RelatedCards) -> Value {
    let by_entity: Vec<Value> = r.by_entity.iter().map(|e| entry_json(e).0).collect();
    let mut rows: Vec<(Value, (String, String, String))> =
        r.by_tracker_row.iter().map(entry_json).collect();
    rows.sort_by(|a, b| a.1.cmp(&b.1));
    serde_json::json!({
        "by_entity": by_entity,
        "by_tracker_row": rows.into_iter().map(|(v, _)| v).collect::<Vec<_>>(),
    })
}
