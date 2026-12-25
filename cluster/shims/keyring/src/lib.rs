//! A sandbox holds no keys. For a provider named in `PAW_GATEWAY_KEYS`
//! ("anthropic,openrouter") it says there is one, and gives a placeholder:
//! Substrate's egress gateway replaces it in the request, outside the sandbox.

pub const PLACEHOLDER: &str = "set-by-the-gateway";

#[derive(Debug)]
pub enum Error {
    NoEntry,
    PlatformFailure(String),
    NoStorageAccess(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoEntry => f.write_str("There's no such key here"),
            Error::PlatformFailure(s) | Error::NoStorageAccess(s) => f.write_str(s),
        }
    }
}
impl std::error::Error for Error {}

pub struct Entry(String);

impl Entry {
    pub fn new(_service: &str, account: &str) -> Result<Entry, Error> {
        Ok(Entry(account.to_string()))
    }
    pub fn get_secret(&self) -> Result<Vec<u8>, Error> {
        let given = std::env::var("PAW_GATEWAY_KEYS").unwrap_or_default();
        let here = given.split(',').map(str::trim).filter(|p| !p.is_empty()).any(|p| self.0 == format!("{p}-api-key"));
        if here { Ok(PLACEHOLDER.into()) } else { Err(Error::NoEntry) }
    }
    pub fn set_secret(&self, _secret: &[u8]) -> Result<(), Error> {
        Err(Error::PlatformFailure("A sandbox keeps no keys.".into()))
    }
    pub fn delete_credential(&self) -> Result<(), Error> {
        Err(Error::NoEntry)
    }
}
