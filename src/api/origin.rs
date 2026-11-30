//! The scheme and host the public pages build their absolute URLs from.
//!
//! Every such URL is the origin followed by a path (`{origin}/sitemap.xml`),
//! so an origin that smuggled in a path, a query or a fragment would bend
//! every URL built on it. Parsing once, here, means nothing downstream has to
//! check again.
//!
//! The origin is also written into HTML attributes, a JSON-LD block and XML.
//! Rather than escape it three ways, it is restricted to characters none of
//! those treat specially: a DNS name or an IP address, an optional port.

use url::{Host, Url};

/// An `http` or `https` origin such as `https://example.org` or
/// `http://localhost:8080`: no credentials, path, query or fragment, and no
/// trailing slash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin(String);

#[derive(Debug, thiserror::Error)]
#[error("{raw} is not a bare http(s) origin: {reason}")]
pub struct InvalidOrigin {
    raw: String,
    reason: &'static str,
}

impl Origin {
    pub fn parse(raw: &str) -> Result<Self, InvalidOrigin> {
        let invalid = |reason| InvalidOrigin {
            raw: raw.to_string(),
            reason,
        };
        let url = Url::parse(raw).map_err(|_| invalid("it does not parse as a URL"))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(invalid("the scheme must be http or https"));
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(invalid("it must not carry credentials"));
        }
        if url.path() != "/" {
            return Err(invalid("it must not have a path"));
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err(invalid("it must not have a query or a fragment"));
        }
        // The url crate accepts characters such as `"` in a domain, which DNS
        // never would and which would break out of an HTML attribute.
        if let Some(Host::Domain(domain)) = url.host()
            && !domain.chars().all(is_dns_name_char)
        {
            return Err(invalid("the host is not a valid DNS name"));
        }
        // The serialisation drops a default port and the trailing slash.
        Ok(Self(url.origin().ascii_serialization()))
    }

    /// The origin a request was addressed to, from its `Host` header.
    /// `scheme` is the caller's to decide: only a trusted proxy can say the
    /// connection was not the one this server saw.
    pub fn of_host(scheme: Scheme, host: &str) -> Result<Self, InvalidOrigin> {
        Self::parse(&format!("{}://{host}", scheme.as_str()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
}

impl Scheme {
    /// Anything but the two schemes a page can be served on is not a scheme.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "http" => Some(Self::Http),
            "https" => Some(Self::Https),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }
}

fn is_dns_name_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '-' || ch == '.'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trailing_slash_is_dropped() {
        let origin = Origin::parse("https://chess.example.org/").unwrap();
        assert_eq!(origin.as_str(), "https://chess.example.org");
    }

    #[test]
    fn a_port_is_kept_unless_it_is_the_default() {
        assert_eq!(
            Origin::parse("http://localhost:8080").unwrap().as_str(),
            "http://localhost:8080"
        );
        assert_eq!(
            Origin::parse("https://example.org:443").unwrap().as_str(),
            "https://example.org"
        );
    }

    #[test]
    fn a_scheme_is_required() {
        assert!(Origin::parse("chess.example.org").is_err());
    }

    #[test]
    fn only_http_and_https_are_accepted() {
        assert!(Origin::parse("ftp://example.org").is_err());
    }

    #[test]
    fn a_path_is_rejected() {
        assert!(Origin::parse("https://example.org/chess").is_err());
    }

    #[test]
    fn a_query_is_rejected() {
        assert!(Origin::parse("https://example.org?preview=1").is_err());
    }

    #[test]
    fn a_fragment_is_rejected() {
        assert!(Origin::parse("https://example.org#top").is_err());
    }

    #[test]
    fn credentials_are_rejected() {
        assert!(Origin::parse("https://user:secret@example.org").is_err());
    }

    #[test]
    fn a_host_with_markup_characters_is_rejected() {
        for raw in [
            "https://a\"b.example",
            "https://a'b.example",
            "https://a>b.example",
            "https://a&b.example",
            "https://a`b.example",
        ] {
            assert!(Origin::parse(raw).is_err(), "{raw} was accepted");
        }
    }

    #[test]
    fn ip_addresses_are_origins_too() {
        assert!(Origin::parse("http://127.0.0.1:8080").is_ok());
        assert!(Origin::parse("http://[::1]:8080").is_ok());
    }

    #[test]
    fn a_host_header_becomes_an_origin() {
        let origin = Origin::of_host(Scheme::Https, "puzzles.example.org").unwrap();
        assert_eq!(origin.as_str(), "https://puzzles.example.org");
    }

    #[test]
    fn a_host_header_carrying_a_path_is_rejected() {
        assert!(Origin::of_host(Scheme::Https, "evil.example/landing").is_err());
    }

    #[test]
    fn only_http_and_https_are_schemes() {
        assert_eq!(Scheme::parse("https"), Some(Scheme::Https));
        assert_eq!(Scheme::parse("javascript"), None);
    }

    #[test]
    fn an_impossible_port_is_rejected() {
        assert!(Origin::parse("https://example.org:99999").is_err());
    }
}
