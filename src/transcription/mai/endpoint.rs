//! Where Azure requests go, from whatever address a person pasted: the
//! resource's name, its endpoint on any of Azure's domains, or a regional
//! endpoint.

/// The two addresses one saved endpoint stands for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Endpoint {
    /// Where clips are uploaded (`https://…`, no trailing slash).
    pub batch: String,
    /// Where live sessions connect (`wss://…`); `None` for a regional
    /// endpoint, which has no live sessions.
    pub realtime: Option<String>,
}

/// The domains that all name one Foundry resource by its first label.
const RESOURCE_DOMAINS: [&str; 3] = [
    ".cognitiveservices.azure.com",
    ".services.ai.azure.com",
    ".openai.azure.com",
];
/// A region's shared Speech endpoint (`eastus.api.cognitive.microsoft.com`).
const REGIONAL_DOMAIN: &str = ".api.cognitive.microsoft.com";

/// The addresses `input` stands for, or why it can't be used. Anything else
/// than a resource's name or a known Azure domain is used as it is, so a
/// custom domain or a sovereign cloud works.
pub fn parse(input: &str) -> Result<Endpoint, &'static str> {
    let input = input.trim();
    if input.is_empty() {
        return Err("it is empty");
    }
    let address = if input.contains("://") {
        input.to_string()
    } else if input.contains(['.', ':', '/']) {
        format!("https://{input}")
    } else if is_resource_name(input) {
        format!(
            "https://{}{}",
            input.to_ascii_lowercase(),
            RESOURCE_DOMAINS[0]
        )
    } else {
        return Err(
            "use the resource's endpoint, such as https://name.cognitiveservices.azure.com",
        );
    };
    let url = url::Url::parse(&address).map_err(|_| "it is not an address")?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("leave out any user name or password");
    }
    let loopback = match url.host() {
        Some(url::Host::Ipv4(host)) => host.is_loopback(),
        Some(url::Host::Ipv6(host)) => host.is_loopback(),
        Some(url::Host::Domain(host)) => host == "localhost",
        None => return Err("it names no host"),
    };
    // The key goes in a header, so it only travels encrypted. A server on
    // this computer is the exception, for testing.
    let secure = match url.scheme() {
        "https" | "wss" => true,
        "http" | "ws" if loopback => false,
        _ => return Err("it must start with https://"),
    };
    let host = url.host_str().ok_or("it names no host")?.to_string();
    let authority = match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.clone(),
    };
    let (http, socket) = if secure {
        ("https", "wss")
    } else {
        ("http", "ws")
    };

    if let Some(name) = RESOURCE_DOMAINS
        .iter()
        .find_map(|domain| host.strip_suffix(domain))
        .filter(|name| is_resource_name(name))
    {
        return Ok(Endpoint {
            batch: format!("https://{name}{}", RESOURCE_DOMAINS[0]),
            realtime: Some(format!("wss://{name}{}", RESOURCE_DOMAINS[1])),
        });
    }
    Ok(Endpoint {
        batch: format!("{http}://{authority}"),
        realtime: (!host.ends_with(REGIONAL_DOMAIN)).then(|| format!("{socket}://{authority}")),
    })
}

/// A resource name as Azure allows it in a custom domain.
fn is_resource_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resource(name: &str) -> Endpoint {
        Endpoint {
            batch: format!("https://{name}.cognitiveservices.azure.com"),
            realtime: Some(format!("wss://{name}.services.ai.azure.com")),
        }
    }

    #[test]
    fn every_way_of_naming_a_resource_gives_the_same_addresses() {
        for input in [
            "my-hex",
            "  My-Hex ",
            "https://my-hex.cognitiveservices.azure.com/",
            "https://my-hex.services.ai.azure.com/api/projects/mine",
            "https://my-hex.openai.azure.com/openai/v1/",
            "my-hex.cognitiveservices.azure.com",
            "wss://my-hex.services.ai.azure.com/mai/v1/realtime?intent=transcription",
        ] {
            assert_eq!(parse(input).unwrap(), resource("my-hex"), "{input}");
        }
    }

    #[test]
    fn a_regional_endpoint_has_no_live_sessions() {
        assert_eq!(
            parse("https://swedencentral.api.cognitive.microsoft.com/").unwrap(),
            Endpoint {
                batch: "https://swedencentral.api.cognitive.microsoft.com".into(),
                realtime: None,
            }
        );
    }

    #[test]
    fn another_host_is_used_as_it_is() {
        assert_eq!(
            parse("https://speech.example.com:8443/path").unwrap(),
            Endpoint {
                batch: "https://speech.example.com:8443".into(),
                realtime: Some("wss://speech.example.com:8443".into()),
            }
        );
        assert_eq!(
            parse("http://127.0.0.1:9000").unwrap(),
            Endpoint {
                batch: "http://127.0.0.1:9000".into(),
                realtime: Some("ws://127.0.0.1:9000".into()),
            }
        );
    }

    #[test]
    fn the_key_is_never_sent_unencrypted_to_another_computer() {
        for input in [
            "http://my-hex.cognitiveservices.azure.com",
            "http://192.168.1.4",
            "ws://my-hex.services.ai.azure.com",
            "ftp://my-hex.cognitiveservices.azure.com",
            "https://user:secret@my-hex.cognitiveservices.azure.com",
            "",
            "two words",
        ] {
            assert!(parse(input).is_err(), "{input:?} must be refused");
        }
    }
}
