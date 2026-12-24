//! URL credential helpers for the Git runner.
use std::borrow::Cow;

/// Replaces embedded credentials in `scheme://user:pass@host/...` with `<credentials>`.
pub fn scrub_url_creds(s: &str) -> Cow<'_, str> {
    let Some((scheme, rest)) = s.split_once("://") else {
        return Cow::Borrowed(s);
    };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let Some((_, host)) = authority.split_once('@') else {
        return Cow::Borrowed(s);
    };
    Cow::Owned(format!(
        "{scheme}://<credentials>@{host}{}",
        &rest[authority_end..]
    ))
}

#[cfg(test)]
mod tests {
    use super::scrub_url_creds;

    #[test]
    fn scrubs_url_credentials() {
        assert_eq!(
            scrub_url_creds("https://user:secret@example.com/org/repo.git"),
            "https://<credentials>@example.com/org/repo.git"
        );
        assert_eq!(
            scrub_url_creds("https://example.com/org/repo.git"),
            "https://example.com/org/repo.git"
        );
    }
}
