#[derive(Debug, Clone)]
pub struct DiscordCredentials {
    pub client_id: String,
    pub client_secret: Option<String>,
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn from_runtime_or_compile_time(name: &str, compile_time: Option<&'static str>) -> Option<String> {
    non_empty(std::env::var(name).ok()).or_else(|| non_empty(compile_time.map(str::to_string)))
}

pub fn redirect_uri() -> String {
    from_runtime_or_compile_time("DISCORD_REDIRECT_URI", option_env!("DISCORD_REDIRECT_URI"))
        .unwrap_or_else(|| "http://localhost".to_string())
}

pub fn load_credentials() -> Option<DiscordCredentials> {
    let client_id = from_runtime_or_compile_time("DISCORD_CLIENT_ID", option_env!("DISCORD_CLIENT_ID"))?;
    let client_secret =
        from_runtime_or_compile_time("DISCORD_CLIENT_SECRET", option_env!("DISCORD_CLIENT_SECRET"));

    Some(DiscordCredentials {
        client_id,
        client_secret,
    })
}

/// Reads `DISCORD_BOT_TOKEN` from the process environment (`dotenvy` is
/// loaded in `lib.rs` before the worker starts).
pub fn env_bot_token() -> Option<String> {
    non_empty(std::env::var(crate::contract::BOT_TOKEN_ENV_VAR).ok())
}

/// Config wins over env. `env` is passed in so the function is pure/testable.
pub fn resolve_bot_token(
    config_token: Option<&str>,
    env_token: Option<&str>,
) -> Option<(String, crate::contract::BotTokenSource)> {
    if let Some(token) = config_token
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        return Some((
            token.to_string(),
            crate::contract::BotTokenSource::Config,
        ));
    }
    if let Some(token) = env_token.map(str::trim).filter(|token| !token.is_empty()) {
        return Some((token.to_string(), crate::contract::BotTokenSource::Env));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::BotTokenSource;

    #[test]
    fn resolve_bot_token_prefers_config_then_env() {
        assert_eq!(
            resolve_bot_token(Some("config-token"), Some("env-token")),
            Some(("config-token".to_string(), BotTokenSource::Config))
        );
        assert_eq!(
            resolve_bot_token(None, Some("env-token")),
            Some(("env-token".to_string(), BotTokenSource::Env))
        );
        assert_eq!(
            resolve_bot_token(Some("   "), Some("  env-token  ")),
            Some(("env-token".to_string(), BotTokenSource::Env))
        );
        assert_eq!(resolve_bot_token(None, None), None);
        assert_eq!(resolve_bot_token(Some(""), Some("  ")), None);
    }
}
