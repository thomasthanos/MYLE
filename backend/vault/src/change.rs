//! Where a website lets one change the password. Many answer at one address
//! for it (`/.well-known/change-password`, a W3C draft browsers use too) and
//! send on to the page itself.

use reqwest::Url;

use crate::icons::{client, icon_host, may_ask};

const CHANGE: &str = "/.well-known/change-password";
/// A site that answers this one too answers anything, and says nothing by it.
const NONSENSE: &str = "/.well-known/resource-that-should-not-exist-whose-status-code-should-not-be-200";

/// The address to open for changing the password of the site at `url`, when
/// the site has one. Asks the site itself, and nobody else.
pub async fn address(url: &str) -> Option<String> {
    let base = Url::parse(&format!("https://{}", icon_host(url)?)).ok().filter(may_ask)?;
    let client = client().ok()?;
    let status = async |path: &str| Some(client.get(base.join(path).ok()?).send().await.ok()?.status());
    let (change, nonsense) = futures_util::future::join(status(CHANGE), status(NONSENSE)).await;
    let there = |status: reqwest::StatusCode| status.is_success() || status.is_redirection();
    (there(change?) && !there(nonsense?)).then(|| base.join(CHANGE).map(String::from).ok())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "uses the network"]
    async fn a_site_with_a_page_for_it_is_found_and_one_without_is_not() {
        assert_eq!(address("https://github.com/login").await.as_deref(), Some("https://github.com/.well-known/change-password"));
        assert_eq!(address("https://example.com").await, None);
    }

    #[tokio::test]
    async fn nothing_on_this_network_is_asked() {
        for url in ["http://192.168.1.1", "localhost:3000", "router.local", "not an address"] {
            assert_eq!(address(url).await, None, "{url}");
        }
    }
}
