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
