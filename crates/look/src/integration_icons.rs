use std::sync::{Arc, LazyLock};

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{AnyElement, App, Image, ImageFormat, IntoElement as _, Styled as _, Window, img};
use http::Uri;
use http::uri::Scheme;

use crate::{IconSize, IconSizing as _, colors};

/// A fallback for a server that supplies no icon. Use the address saved in Roundhouse, before the worker proxies it.
pub fn integration_icon(url: &str, window: &Window, cx: &App) -> Option<AnyElement> {
    Some(match mark(url)? {
        Mark::GitHub => Icon::new(IconName::Github)
            .sized(IconSize::Regular, window)
            .text_color(colors(cx).text_muted)
            .flex_none()
            .into_any_element(),
        Mark::File(path) => img(path).size(IconSize::Large.size(window)).flex_none().into_any_element(),
        Mark::Image(image, size) => img(image).size(size.size(window)).flex_none().into_any_element(),
    })
}

enum Mark {
    GitHub,
    File(&'static str),
    Image(Arc<Image>, IconSize),
}

// Give GPUI the same image on every frame. Each mark is embedded at twice its display size.
macro_rules! png {
    ($name:literal, $size:ident) => {{
        static IMAGE: LazyLock<Arc<Image>> = LazyLock::new(|| {
            let bytes = include_bytes!(concat!("../integration-icons/", $name, ".png"));
            Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
        });
        Mark::Image(Arc::clone(&IMAGE), IconSize::$size)
    }};
}

fn mark(url: &str) -> Option<Mark> {
    let uri = url.parse::<Uri>().ok()?;
    if uri.scheme() != Some(&Scheme::HTTPS) || url.contains('#') {
        return None;
    }
    // Match the whole authority. A username or a different port can point at another service.
    let authority = uri.authority()?.as_str();
    let host = authority.strip_suffix(":443").unwrap_or(authority).to_ascii_lowercase();
    let path = uri.path().trim_end_matches('/');
    if path.split('/').any(|segment| matches!(segment, "." | "..")) {
        return None;
    }
    match host.as_str() {
        "api.githubcopilot.com" if path == "/mcp" || path.starts_with("/mcp/") => Some(Mark::GitHub),
        "dhi.io" if path == "/mcp" => Some(Mark::File("file-icons/docker.svg")),
        "gitlab.com" if path == "/api/v4/mcp" => Some(Mark::File("file-icons/gitlab.svg")),
        "huggingface.co" if path == "/mcp" => Some(png!("hugging-face", Regular)),
        "ai.todoist.net" if path == "/mcp" => Some(png!("todoist", Regular)),
        "api.mobbin.com" if path == "/mcp" => Some(png!("mobbin", Large)),
        "netlify-mcp.netlify.app" if path == "/mcp" => Some(Mark::File("file-icons/netlify.svg")),
        "firebasedataconnect.googleapis.com" if path == "/mcp" => Some(Mark::File("file-icons/firebase.svg")),
        "cloud.googleapis.com"
        | "cloudcli.googleapis.com"
        | "compute.googleapis.com"
        | "container.googleapis.com"
        | "bigquery.googleapis.com"
        | "aiplatform.googleapis.com"
        | "firestore.googleapis.com"
            if path == "/mcp" =>
        {
            Some(Mark::File("file-icons/gcp.svg"))
        }
        host if subdomain(host, ".mcp.playwright.microsoft.com")
            && path.starts_with("/playwrightworkspaces/")
            && path.ends_with("/mcp") =>
        {
            Some(Mark::File("file-icons/playwright.svg"))
        }
        host => dedicated(host),
    }
}

// Only service-owned MCP domains. Shared hosts need a path check above.
fn dedicated(host: &str) -> Option<Mark> {
    Some(match host {
        "mcp.airtable.com" => png!("airtable", Large),
        "mcp.artificialanalysis.ai" => png!("artificial-analysis", Regular),
        "mcp.asana.com" => png!("asana", Regular),
        "mcp.atlassian.com" => png!("atlassian", Regular),
        "mcp.browserbase.com" => png!("browserbase", Regular),
        "mcp.canva.com" => png!("canva", Regular),
        "mcp.context7.com" => png!("context7", Regular),
        "mcp.dropbox.com" => png!("dropbox", Large),
        "mcp.exa.ai" => png!("exa", Regular),
        "mcp.figma.com" => Mark::File("file-icons/figma.svg"),
        "mcp.firecrawl.dev" => png!("firecrawl", Large),
        "calendarmcp.googleapis.com" => png!("google-calendar", Regular),
        "docsmcp.googleapis.com" => png!("google-docs", Regular),
        "drivemcp.googleapis.com" => png!("google-drive", Regular),
        "gmailmcp.googleapis.com" => png!("gmail", Large),
        "sheetsmcp.googleapis.com" => png!("google-sheets", Regular),
        "mcp.linear.app" => png!("linear", Regular),
        "mcp.miro.com" => png!("miro", Regular),
        "mcp.mongodb.com" => png!("mongodb", Large),
        "mcp.neon.tech" => png!("neon", Regular),
        "mcp.netlify.com" => Mark::File("file-icons/netlify.svg"),
        "mcp.notion.com" => png!("notion", Regular),
        "mcp.posthog.com" => png!("posthog", Large),
        "mcp.postman.com" | "mcp.eu.postman.com" => png!("postman", Regular),
        "mcp.railway.com" => png!("railway", Regular),
        "cloud.mcp.redis.io" => png!("redis", Regular),
        "mcp.sentry.dev" => Mark::File("file-icons/sentry.svg"),
        "mcp.slack.com" => png!("slack", Regular),
        "mcp.stripe.com" => png!("stripe", Regular),
        "mcp.supabase.com" => png!("supabase", Regular),
        "mcp.tavily.com" => png!("tavily", Regular),
        "mcp.trello.com" => png!("trello", Regular),
        "mcp.vercel.com" => Mark::File("file-icons/vercel.svg"),
        host if host == "mcp.cloudflare.com" || subdomain(host, ".mcp.cloudflare.com") => png!("cloudflare", Large),
        host if aws_endpoint(host) => png!("aws", Large),
        "mcp.datadoghq.com"
        | "mcp.datadoghq.eu"
        | "mcp.us3.datadoghq.com"
        | "mcp.us5.datadoghq.com"
        | "mcp.ap1.datadoghq.com"
        | "mcp.ap2.datadoghq.com"
        | "mcp.uk1.datadoghq.com" => png!("datadog", Large),
        _ => return None,
    })
}

fn aws_endpoint(host: &str) -> bool {
    matches!(
        host,
        "knowledge-mcp.global.api.aws"
            | "aws-mcp.us-east-1.api.aws"
            | "aws-mcp.us-west-2.api.aws"
            | "aws-mcp.ap-southeast-1.api.aws"
            | "aws-mcp.ap-southeast-2.api.aws"
            | "aws-mcp.ap-northeast-1.api.aws"
            | "aws-mcp.eu-central-1.api.aws"
            | "aws-mcp.eu-west-1.api.aws"
            | "aws-mcp.eu-west-2.api.aws"
    )
}

fn subdomain(host: &str, suffix: &str) -> bool {
    host.strip_suffix(suffix).is_some_and(|label| {
        !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_icon_asset;

    #[test]
    fn a_query_or_an_explicit_https_port_keeps_the_same_mark() {
        let image = |url| {
            let Some(Mark::Image(image, IconSize::Regular)) = mark(url) else {
                panic!("expected the Artificial Analysis icon");
            };
            image
        };
        let plain = image("https://mcp.artificialanalysis.ai/mcp");
        let query = image("https://MCP.ArtificialAnalysis.AI:443/mcp/?mode=read");
        assert!(Arc::ptr_eq(&plain, &query));
        assert_eq!(plain.bytes.as_slice(), include_bytes!("../integration-icons/artificial-analysis.png"));
    }

    #[test]
    fn service_hosts_and_their_regional_addresses() {
        for url in [
            "https://mcp.linear.app/sse",
            "https://mcp.context7.com/mcp",
            "https://api.mobbin.com/mcp",
            "https://mcp.cloudflare.com/mcp",
            "https://ai-gateway.mcp.cloudflare.com/mcp",
            "https://mcp.ap2.datadoghq.com/v1/mcp",
            "https://aws-mcp.us-west-2.api.aws/mcp",
            "https://drivemcp.googleapis.com/mcp/v1",
            "https://huggingface.co/mcp?login",
            "https://mcp.stripe.com",
        ] {
            assert!(matches!(mark(url), Some(Mark::Image(..))), "{url}");
        }
        assert!(matches!(mark("https://api.githubcopilot.com/mcp/x/issues/readonly"), Some(Mark::GitHub)));
    }

    #[test]
    fn every_reused_file_icon_is_embedded() {
        for url in [
            "https://dhi.io/mcp",
            "https://gitlab.com/api/v4/mcp/",
            "https://firebasedataconnect.googleapis.com/mcp",
            "https://bigquery.googleapis.com/mcp",
            "https://eastus.mcp.playwright.microsoft.com/playwrightworkspaces/demo/mcp",
            "https://mcp.figma.com/mcp",
            "https://mcp.netlify.com/mcp",
            "https://mcp.sentry.dev/mcp",
            "https://mcp.vercel.com/example/project",
        ] {
            let Some(Mark::File(path)) = mark(url) else {
                panic!("expected a file icon for {url}");
            };
            assert!(file_icon_asset(path).is_some(), "{path}");
        }
    }

    #[test]
    fn labels_lookalikes_and_unrelated_paths_get_no_mark() {
        for value in [
            "Linear",
            "plugin:context7:context7",
            "mcp.linear.app",
            "http://mcp.linear.app/mcp",
            "https://mcp.linear.app:444/mcp",
            "https://mcp.linear.app@other.example/mcp",
            "https://other.example@mcp.linear.app/mcp",
            "https://mcp.linear.app.example/mcp",
            "https://other.example/mcp?server=https://mcp.linear.app",
            "https://linear.example/mcp",
            "https://api.mobbin.com/other",
            "https://gitlab.com/example/mcp",
            "https://api.githubcopilot.com/mcp/../other",
            "https://api.githubcopilot.com/mcp-copy",
            "https://huggingface.co/spaces/example/mcp",
            "https://other.example.mcp.cloudflare.com/mcp",
            "https://other.example@docs.mcp.cloudflare.com/mcp",
            "https://docs-mcp.cloudflare.com/mcp",
            "https://example.netlify.app/mcp",
            "http://127.0.0.1:3000/mcp",
        ] {
            assert!(mark(value).is_none(), "{value}");
        }
    }
}
