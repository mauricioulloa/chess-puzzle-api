//! The scheme and host the public pages build their absolute URLs from.
//!
//! Every such URL is the origin followed by a path (`{origin}/sitemap.xml`),
//! so an origin that smuggled in a path, a query or a fragment would bend
//! every URL built on it. Parsing once, here, means nothing downstream has to
//! check again.

use url::Url;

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
        // The serialisation drops a default port and the trailing slash.
        Ok(Self(url.origin().ascii_serialization()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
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
    fn an_impossible_port_is_rejected() {
        assert!(Origin::parse("https://example.org:99999").is_err());
    }
}
