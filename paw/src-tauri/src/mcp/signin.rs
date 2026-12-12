//! Signing in to remote MCP servers that ask for it (OAuth, as the MCP
//! specification describes it).
//!
//! A server that answers 401 needs a sign-in. Paw finds its authorization
//! server from the server's metadata, registers itself there (Dynamic Client
//! Registration, or a Client ID Metadata Document where the server offers
//! one), opens the browser at the sign-in page and waits on localhost for the
//! browser to come back with the code, which it trades for tokens (PKCE).
//! The tokens and the client registration are one Keychain item per server
//! address (`mcp-oauth-…`); Paw Agent's connection reads it, refreshes the
//! token when it runs out and saves the new one there.
//!
//! A server with its own `Authorization` header doesn't use any of this.

use super::McpServer;
use crate::paw_agent::{keychain, oauth};
use rmcp::transport::auth::{
    AuthClient, AuthError, AuthorizationManager, AuthorizationRequest, AuthorizationSession, CredentialStore, StoredCredentials,
};

/// The Keychain item for a server's sign-in: by address, so renaming the
/// server (or listing it for two agents) keeps it.
pub fn account(url: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, url.trim().trim_end_matches('/').as_bytes());
    let hex: String = digest.as_ref()[..8].iter().map(|b| format!("{b:02x}")).collect();
    format!("mcp-oauth-{hex}")
}

/// Is the server set up with its own Authorization header (a token pasted in)?
pub fn has_own_auth(s: &McpServer) -> bool {
    s.headers.keys().any(|k| k.eq_ignore_ascii_case("authorization"))
}

/// Can this server use a sign-in at all: remote, no header of its own.
pub fn applies(s: &McpServer) -> bool {
    s.transport == "http" && !s.url.trim().is_empty() && !has_own_auth(s)
}

/// Is a sign-in saved for this address? Never asks for the Keychain.
pub fn signed_in(url: &str) -> bool {
    keychain::has_item(&account(url))
}

/// The sign-in's tokens in Paw's Keychain item.
struct KeychainStore {
    account: String,
}

fn store_error(e: impl std::fmt::Display) -> AuthError {
    AuthError::CredentialStoreError(e.to_string())
}

#[async_trait::async_trait]
impl CredentialStore for KeychainStore {
    async fn load(&self) -> Result<Option<StoredCredentials>, AuthError> {
        match keychain::item(&self.account) {
            Some(text) => serde_json::from_str(&text).map(Some).map_err(store_error),
            None => Ok(None),
        }
    }

    async fn save(&self, credentials: StoredCredentials) -> Result<(), AuthError> {
        let text = serde_json::to_string(&credentials).map_err(store_error)?;
        keychain::set_item(&self.account, &text).map_err(store_error)
    }

    async fn clear(&self) -> Result<(), AuthError> {
        keychain::delete_item(&self.account).map_err(store_error)
    }
}

/// What went wrong, in words, for the MCP panel or the agent's start-up line.
fn say(e: &AuthError) -> String {
    match e {
        AuthError::AuthorizationRequired | AuthError::TokenRefreshRejected(..) => {
            "the sign-in ran out: sign in again (MCP panel › right-click the server › Sign in again)".into()
        }
        other => other.to_string(),
    }
}

async fn manager(url: &str, store: impl CredentialStore + 'static) -> Result<AuthorizationManager, String> {
    let mut m = AuthorizationManager::new(url).await.map_err(|e| format!("{url} isn't a usable address: {e}"))?;
    m.set_credential_store(store);
    Ok(m)
}

/// Knock without credentials: an `initialize` the way an MCP client starts.
async fn knock(url: &str, wait: std::time::Duration) -> Option<reqwest::Response> {
    let hello = serde_json::json!({
        "jsonrpc": "2.0", "id": 0, "method": "initialize",
        "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "Paw", "version": env!("CARGO_PKG_VERSION") } }
    });
    reqwest::Client::new()
        .post(url)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .body(hello.to_string())
        .timeout(wait)
        .send()
        .await
        .ok()
}

/// The `WWW-Authenticate` header a server sends when it wants a sign-in,
/// which says where its metadata is. None: it let us in, or didn't say.
async fn challenge(url: &str) -> Option<String> {
    let reply = knock(url, std::time::Duration::from_secs(15)).await?;
    if reply.status() != reqwest::StatusCode::UNAUTHORIZED {
        return None;
    }
    reply.headers().get("www-authenticate").and_then(|v| v.to_str().ok()).map(String::from)
}

/// Does the server want a sign-in? Asks it once, without credentials.
pub async fn needs_sign_in(url: &str) -> bool {
    knock(url, std::time::Duration::from_secs(8)).await.is_some_and(|r| r.status() == reqwest::StatusCode::UNAUTHORIZED)
}

/// Sign in to the server at `url`: the browser opens at its sign-in page,
/// and this returns once it has come back (or the sign-in failed).
/// `open` opens the browser (the app's own opener, swapped in tests).
pub async fn sign_in(name: &str, url: &str, open: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
    sign_in_to(name, url, KeychainStore { account: account(url) }, open).await
}

async fn sign_in_to(name: &str, url: &str, store: impl CredentialStore + 'static, open: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
    let site = reqwest::Url::parse(url).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_else(|| url.to_string());
    let (listener, redirect_uri) = oauth::listen().await?;
    let mut m = manager(url, store).await?;
    let challenge = challenge(url).await;
    let metadata = m
        .resolve_metadata_from_challenge(challenge.as_deref())
        .await
        .map_err(|e| format!("{site} doesn't say where to sign in ({e}); if it takes a token instead, add it as an Authorization header"))?;
    m.set_metadata(metadata.metadata);
    let request = AuthorizationRequest::new(redirect_uri).with_client_name("Paw").with_initial_scope_selection();
    let request = match &challenge {
        Some(c) => request.with_challenge(c.clone()),
        None => request,
    };
    let session = AuthorizationSession::new(m, request).await.map_err(|(_, e)| format!("{site} wouldn't let Paw sign in: {e}"))?;
    open(session.get_authorization_url())?;
    let back = tokio::time::timeout(oauth::SIGN_IN_TIMEOUT, oauth::redirect(&listener, name, &site))
        .await
        .map_err(|_| "The browser didn't come back within 10 minutes. Try again.".to_string())??;
    session
        .handle_callback_with_issuer(&back.code, &back.state, back.issuer.as_deref())
        .await
        .map_err(|e| format!("{site} didn't accept the sign-in: {e}"))?;
    Ok(())
}

/// Forget the server's sign-in.
pub fn sign_out(url: &str) -> Result<(), String> {
    keychain::delete_item(&account(url))
}

/// An HTTP client that sends the saved sign-in's token (refreshing it when
/// it runs out), or None when there's no sign-in for this address.
pub async fn client(url: &str) -> Result<Option<AuthClient<reqwest::Client>>, String> {
    if !signed_in(url) {
        return Ok(None);
    }
    authorized(url, KeychainStore { account: account(url) }).await.map(Some)
}

async fn authorized(url: &str, store: impl CredentialStore + 'static) -> Result<AuthClient<reqwest::Client>, String> {
    let mut m = manager(url, store).await?;
    match m.initialize_from_store().await {
        Ok(true) => Ok(AuthClient::new(reqwest::Client::new(), m)),
        // Nothing saved, or the server moved to another authorization server: sign in again.
        Ok(false) => Err(say(&AuthError::AuthorizationRequired)),
        Err(e) => Err(say(&e)),
    }
}

/// A connection error, in words, when it means the server wants a sign-in.
pub fn explain(error: &str, signed_in: bool) -> Option<String> {
    let auth = error.contains("Auth required") || error.contains("AuthRequired") || error.contains("401");
    auth.then(|| {
        if signed_in {
            "the sign-in ran out or was refused: sign in again (MCP panel › right-click the server › Sign in again)".into()
        } else {
            "it wants you to sign in: MCP panel › the server's Sign in button".into()
        }
    })
}

#[cfg(test)]
mod tests;
