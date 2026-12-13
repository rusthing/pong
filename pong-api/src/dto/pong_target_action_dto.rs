use crate::dic::ProbeProtocol;
use robotech::api::U64;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// 立即执行一批目标；会写历史并参与状态/报警迁移。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PongTargetRunDto {
    /// 目标 ID 列表。
    pub ids: Vec<U64>,
}

/// 按已保存目标试跑，不写状态、历史或报警。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PongTargetTestDto {
    /// 目标 ID。
    pub id: U64,
}

/// 试跑编辑中的草稿；id 存在时未提交的秘密头沿用已保存值。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PongTargetTestDraftDto {
    /// 编辑中的目标 ID；新增时为空。
    pub id: Option<U64>,
    /// 协议。
    pub protocol: ProbeProtocol,
    /// 规范化前的协议配置 JSON。
    pub config_json: String,
    /// 本次提交的明文秘密头；None=未提交并按 id 保留旧值，
    /// Some(null)=显式清空，Some("{...}")=使用本次值（空 JSON 对象同样表示清空）。
    #[serde(
        default,
        deserialize_with = "wheel_rs::serde::option_option_serde::deserialize",
        serialize_with = "wheel_rs::serde::option_option_serde::serialize",
        skip_serializing_if = "wheel_rs::serde::option_option_serde::is_none"
    )]
    pub secret_json: Option<Option<crate::dto::SecretText>>,
    /// 单次超时毫秒。
    pub timeout_ms: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::SecretText;

    #[test]
    fn draft_secret_json_distinguishes_missing_null_and_value() {
        let missing: PongTargetTestDraftDto =
            serde_json::from_str(r#"{"protocol":2,"configJson":"{}","timeoutMs":1000}"#).unwrap();
        assert!(missing.secret_json.is_none());

        let cleared: PongTargetTestDraftDto = serde_json::from_str(
            r#"{"protocol":2,"configJson":"{}","secretJson":null,"timeoutMs":1000}"#,
        )
        .unwrap();
        assert!(matches!(cleared.secret_json, Some(None)));

        let replaced: PongTargetTestDraftDto = serde_json::from_str(
            r#"{"protocol":2,"configJson":"{}","secretJson":"{\"X\":\"v\"}","timeoutMs":1000}"#,
        )
        .unwrap();
        assert_eq!(
            replaced
                .secret_json
                .flatten()
                .map(|value| value.into_inner()),
            Some(r#"{"X":"v"}"#.to_string())
        );
    }

    #[test]
    fn generated_modify_dto_distinguishes_missing_null_and_value() {
        let missing: crate::dto::PongTargetModifyDto =
            serde_json::from_str(r#"{"id":"1"}"#).unwrap();
        assert!(missing.group_id.is_none());
        assert!(missing.silence_until_ms.is_none());
        assert!(missing.secret_json.is_none());

        let cleared: crate::dto::PongTargetModifyDto = serde_json::from_str(
            r#"{"id":"1","groupId":null,"silenceUntilMs":null,"secretJson":null}"#,
        )
        .unwrap();
        assert!(matches!(cleared.group_id, Some(None)));
        assert!(matches!(cleared.silence_until_ms, Some(None)));
        assert!(matches!(cleared.secret_json, Some(None)));

        let values: crate::dto::PongTargetModifyDto = serde_json::from_str(
            r#"{"id":"1","groupId":"2","silenceUntilMs":"3","secretJson":"{}"}"#,
        )
        .unwrap();
        assert_eq!(values.group_id.flatten().map(|v| v.0), Some(2));
        assert_eq!(values.silence_until_ms.flatten().map(|v| v.0), Some(3));
        assert_eq!(
            values.secret_json.flatten().map(|v| v.into_inner()),
            Some("{}".into())
        );
    }

    #[test]
    fn generated_add_dto_debug_does_not_leak_secret_values() {
        let dto = crate::dto::PongTargetAddDto {
            secret_json: Some(Some(SecretText::from(
                r#"{"Cookie":"session=never-print-me"}"#,
            ))),
            ..Default::default()
        };
        let debug = format!("{dto:?}");
        assert!(!debug.contains("never-print-me"));
        assert!(debug.contains("[REDACTED]"));
    }

    #[test]
    fn draft_debug_does_not_leak_secret_values() {
        let dto = PongTargetTestDraftDto {
            secret_json: Some(Some(SecretText::from(
                r#"{"Authorization":"Bearer never-print-me"}"#,
            ))),
            ..Default::default()
        };
        let debug = format!("{dto:?}");
        assert!(!debug.contains("never-print-me"));
        assert!(debug.contains("[REDACTED]"));
    }
}

/// 行内启停。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PongTargetEnabledDto {
    /// 目标 ID。
    pub id: U64,
    /// 是否启用。
    pub enabled: bool,
}

/// 设置或取消静默。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PongTargetSilenceDto {
    /// 目标 ID。
    pub id: U64,
    /// 静默截止毫秒；cancel=true 时忽略。
    pub silence_until_ms: u64,
    /// 是否取消静默。
    #[serde(default)]
    pub cancel: bool,
}

/// 按分组树/协议/状态分页查询目标。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PongTargetPageDto {
    /// 分组 treeCode；空=全部，__ungrouped=未分组，其它=整棵子树。
    pub tree_code: Option<String>,
    /// 协议。
    pub protocol: Option<ProbeProtocol>,
    /// 当前状态。
    pub status: Option<i16>,
    /// 是否启用。
    pub enabled: Option<bool>,
    /// 标签 JSON 对象，全部匹配。
    pub tags_json: Option<String>,
    /// 编码/名称/地址关键字。
    pub keyword: Option<String>,
    /// 页码。
    pub page_num: Option<u64>,
    /// 页大小。
    pub page_size: Option<u64>,
}

/// 历史筛选。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PongRunPageDto {
    /// 目标 ID。
    pub target_id: Option<U64>,
    /// 状态。
    pub status: Option<i16>,
    /// 协议。
    pub protocol: Option<ProbeProtocol>,
    /// 是否手动执行。
    pub manual: Option<bool>,
    /// 起始时间（含）。
    pub begin_ms: Option<U64>,
    /// 结束时间（不含）。
    pub end_ms: Option<U64>,
    /// 关键字。
    pub keyword: Option<String>,
    /// 页码。
    pub page_num: Option<u64>,
    /// 页大小。
    pub page_size: Option<u64>,
}
