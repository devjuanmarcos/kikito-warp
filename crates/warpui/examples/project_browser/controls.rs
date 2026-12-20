use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use futures::future::{Either, select};
use futures_timer::Delay;
use warpui::windowing::winit::browser::{
    BrowserNavigationObserver, BrowserNavigationState, BrowserNavigationStatus, BrowserPage,
};

pub(super) fn fixture_url(value: &str) -> Result<url::Url> {
    let url = url::Url::parse(value)?;
    let loopback = match url.host() {
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        Some(url::Host::Domain(domain)) => domain == "localhost",
        None => false,
    };
    anyhow::ensure!(
        url.scheme() == "http" && loopback,
        "navigation controls probe requires an HTTP loopback fixture"
    );
    Ok(url)
}

pub(super) async fn exercise(page: &BrowserPage, value: &str) -> Result<i32> {
    let original = fixture_url(value)?;
    let mut observer = page.observe_navigation()?;
    page.navigate(original.as_str())?;
    loaded(&mut observer, original.as_str(), None, "initial document").await?;
    anyhow::ensure!(
        page.go_forward().is_err(),
        "fresh page unexpectedly accepted forward navigation"
    );

    let mut next = original.clone();
    next.query_pairs_mut()
        .append_pair("native_controls_probe", "next");
    observer = page.navigate_observed(next.as_str())?;
    let next_id = loaded(&mut observer, next.as_str(), None, "observed navigation").await?;
    page.go_back()?;
    let back_id = loaded(
        &mut observer,
        original.as_str(),
        Some(next_id),
        "native back",
    )
    .await?;
    page.go_forward()?;
    let forward_id = loaded(
        &mut observer,
        next.as_str(),
        Some(back_id),
        "native forward",
    )
    .await?;
    page.reload()?;
    let reload_id = loaded(
        &mut observer,
        next.as_str(),
        Some(forward_id),
        "native reload",
    )
    .await?;

    let mut slow = original.clone();
    slow.set_path("/native-control-slow");
    slow.set_query(None);
    slow.set_fragment(None);
    page.navigate(slow.as_str())?;
    let starting = wait_for(&mut observer, "slow navigation start", |state| {
        matches!(state.navigation, Some(BrowserNavigationStatus::Starting { id }) if id != reload_id)
    }).await?;
    let Some(BrowserNavigationStatus::Starting { id: slow_id }) = starting.navigation else {
        bail!("slow navigation did not start")
    };
    page.stop()?;
    let stopped = wait_for(&mut observer, "native stop completion", |state| {
        matches!(state.navigation, Some(BrowserNavigationStatus::Completed { id, .. }) if id == slow_id)
    }).await?;
    let Some(BrowserNavigationStatus::Completed {
        success, web_error, ..
    }) = stopped.navigation
    else {
        bail!("stop did not complete")
    };
    anyhow::ensure!(
        !success && web_error != 0,
        "native stop did not report an interrupted navigation"
    );

    page.navigate(original.as_str())?;
    loaded(
        &mut observer,
        original.as_str(),
        Some(slow_id),
        "document after stop",
    )
    .await?;
    Ok(web_error)
}

async fn loaded(
    observer: &mut BrowserNavigationObserver,
    url: &str,
    previous_id: Option<u64>,
    label: &'static str,
) -> Result<u64> {
    let state = wait_for(observer, label, |state| {
        matches!(state.navigation, Some(BrowserNavigationStatus::Completed { id, .. }) if previous_id.is_none_or(|previous| previous != id))
    }).await?;
    let Some(BrowserNavigationStatus::Completed {
        id,
        success,
        web_error,
    }) = state.navigation
    else {
        bail!("missing completion for {label}")
    };
    anyhow::ensure!(success, "{label} failed with native web error {web_error}");
    anyhow::ensure!(state.url == url, "{label} completed at an unexpected URL");
    anyhow::ensure!(
        state.document_revision > 0,
        "{label} did not observe a document"
    );
    Ok(id)
}

async fn wait_for(
    observer: &mut BrowserNavigationObserver,
    label: &'static str,
    ready: impl Fn(&BrowserNavigationState) -> bool,
) -> Result<BrowserNavigationState> {
    let event = async {
        loop {
            let state = observer
                .next()
                .await
                .context("native navigation observer closed")?
                .map_err(anyhow::Error::msg)?;
            if ready(&state) {
                return Ok(state);
            }
        }
    };
    match select(
        Box::pin(event),
        Box::pin(Delay::new(Duration::from_secs(20))),
    )
    .await
    {
        Either::Left((result, _timer)) => result,
        Either::Right(((), _event)) => bail!("timed out waiting for {label}"),
    }
}

#[cfg(test)]
#[path = "controls_tests.rs"]
mod tests;
