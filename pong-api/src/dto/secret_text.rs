use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// 请求中的敏感文本。
///
/// JSON 与普通字符串完全一致，但 `Debug` 永不输出原值。robotech 生成的
/// Add/Modify/Save/Sync DTO 会由 `#[log_call]` 整体打印，因此必须在类型层
/// 脱敏，不能只依赖调用方记得加 `skip_log`。
#[derive(Clone, Default, PartialEq, Eq, utoipa::ToSchema)]
pub struct SecretText(String);

impl SecretText {
    /// 取出明文；仅限服务端校验、加密或执行路径。
    pub fn into_inner(self) -> String {
        self.0
    }

    /// 以只读方式取出明文。
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// 供宏生成的 QueryDto 条件构造使用；秘密字段不应作为查询条件。
    pub fn value(&self) -> &str {
        &self.0
    }
}

impl From<String> for SecretText {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for SecretText {
    fn from(value: &str) -> Self {
        Self(value.to_string())
    }
}

impl From<SecretText> for String {
    fn from(value: SecretText) -> Self {
        value.0
    }
}

impl AsRef<str> for SecretText {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl fmt::Display for SecretText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl Serialize for SecretText {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for SecretText {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        String::deserialize(deserializer).map(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_and_display_never_expose_value() {
        let secret = SecretText::from("Bearer super-secret");
        assert!(!format!("{secret:?}").contains("super-secret"));
        assert!(!format!("{secret}").contains("super-secret"));
        assert_eq!(secret.as_str(), "Bearer super-secret");
    }

    #[test]
    fn json_remains_a_plain_string() {
        let secret = SecretText::from("secret-value");
        assert_eq!(serde_json::to_string(&secret).unwrap(), "\"secret-value\"");
        let decoded: SecretText = serde_json::from_str("\"secret-value\"").unwrap();
        assert_eq!(decoded, secret);
    }
}
