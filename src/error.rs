use std::fmt;
use std::time::{Duration, SystemTime};
use thiserror::Error;

/// Result alias using the SDK's [`Error`] type.
pub type Result<T> = std::result::Result<T, Error>;

/// Typed error enum returned by [`crate::Client`] operations.
///
/// `code` is the code the API sent, as is. The API can add new ones. It is `None` only when
/// the response had none.
///
/// Neither [`std::fmt::Display`] nor [`std::fmt::Debug`] will ever include
/// `Authorization` headers or Bearer token values.
#[derive(Debug, Error)]
pub enum Error {
    /// Authentication or authorization failure (HTTP 401 or 403), or missing token.
    #[error("authentication error (status {status}): {message}")]
    Authentication {
        status: u16,
        code: Option<String>,
        message: String,
    },

    /// HTTP 402. `code` says which one it is:
    ///
    /// - `payment_required`: the Free plan does not include this.
    /// - `row_limit_reached`: the rows of this month are used up, or an export has more
    ///   rows than are left.
    #[error("payment required ({}): {message}", code.as_deref().unwrap_or("no code"))]
    PaymentRequired {
        code: Option<String>,
        message: String,
        /// Where to upgrade. `None` when a bigger plan does not help.
        checkout_url: Option<String>,
        /// RFC 3339 time the next rows come, if the API sent it.
        resets_at: Option<String>,
    },

    /// Rate limit exceeded (HTTP 429).
    #[error("rate limited: {message}")]
    RateLimited {
        code: Option<String>,
        message: String,
        retry_after_seconds: Option<u64>,
    },

    /// Requested dataset or export was not found (HTTP 404).
    #[error("not found: {message}")]
    NotFound {
        code: Option<String>,
        message: String,
    },

    /// Invalid filter, sort field, format, or request payload (HTTP 400).
    #[error("invalid request: {message}")]
    InvalidRequest {
        code: Option<String>,
        message: String,
    },

    /// Any other non-2xx HTTP response from the API.
    #[error("api error (status {status}): {message}")]
    Api {
        status: u16,
        code: Option<String>,
        message: String,
    },

    /// Network, TLS, timeout, URL, or serialization/deserialization error.
    #[error("transport error: {message}")]
    Transport { message: String },
}

/// Returned by [`crate::Client::query_all`] and [`crate::Client::query_all_typed`] when a page
/// fails.
///
/// `rows` has every row of the pages before it. They count against the monthly quota, so use
/// them before you handle `error`. There is no conversion into [`Error`], because it would
/// drop them without a word.
#[derive(Error)]
#[error("stopped after {} rows: {error}", rows.len())]
pub struct QueryAllError<T> {
    pub rows: Vec<T>,
    #[source]
    pub error: Error,
}

impl<T> fmt::Debug for QueryAllError<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QueryAllError")
            .field("rows", &self.rows.len())
            .field("error", &self.error)
            .finish()
    }
}

/// Redacts any occurrence of the configured token or Bearer/Authorization credentials
/// from an error message so secrets are never leaked via Display, Debug, or logs.
pub(crate) fn sanitize_message(message: &str, token: Option<&str>) -> String {
    let mut sanitized = message.to_owned();

    if let Some(secret) = token {
        if !secret.is_empty() {
            sanitized = sanitized.replace(secret, "[REDACTED]");
        }
    }

    sanitized = redact_bearer_tokens(&sanitized);
    sanitized
}

fn redact_bearer_tokens(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(pos) = find_ascii_case_insensitive(rest, "bearer ") {
        let prefix_end = pos + "bearer ".len();
        out.push_str(&rest[..prefix_end]);
        let after = &rest[prefix_end..];
        let token_len = after
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | '}'))
            .unwrap_or(after.len());
        if token_len > 0 {
            out.push_str("[REDACTED]");
            rest = &after[token_len..];
        } else {
            rest = after;
        }
    }

    out.push_str(rest);
    out
}

fn find_ascii_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    let needle_bytes = needle.as_bytes();
    let haystack_bytes = haystack.as_bytes();
    if needle_bytes.is_empty() || needle_bytes.len() > haystack_bytes.len() {
        return None;
    }

    haystack_bytes
        .windows(needle_bytes.len())
        .position(|window| window.eq_ignore_ascii_case(needle_bytes))
}

/// Parses an HTTP `Retry-After` header value into a [`Duration`].
///
/// Supports both delta-seconds (e.g. `"5"`) and HTTP-date formats per RFC 9110.
pub(crate) fn parse_retry_after(value: &str, now: SystemTime) -> Option<Duration> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Ok(seconds) = trimmed.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }

    if let Ok(target) = httpdate::parse_http_date(trimmed) {
        return match target.duration_since(now) {
            Ok(delta) => Some(delta),
            Err(_) => Some(Duration::ZERO),
        };
    }

    None
}

/// Converts a [`Duration`] to whole seconds, rounding any fractional second upward
/// so callers never under-report the required wait window.
pub(crate) fn duration_to_ceil_secs(duration: Duration) -> u64 {
    if duration.subsec_nanos() > 0 {
        duration.as_secs().saturating_add(1)
    } else {
        duration.as_secs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_redacts_token_and_bearer() {
        let msg = "Invalid header Authorization: Bearer dfs_super_secret_123 for token dfs_super_secret_123";
        let out = sanitize_message(msg, Some("dfs_super_secret_123"));
        assert!(!out.contains("dfs_super_secret_123"));
        assert!(out.contains("[REDACTED]"));
    }

    #[test]
    fn parse_retry_after_delta_seconds() {
        let now = SystemTime::now();
        assert_eq!(parse_retry_after("12", now), Some(Duration::from_secs(12)));
        assert_eq!(parse_retry_after(" 0 ", now), Some(Duration::from_secs(0)));
        assert_eq!(parse_retry_after("-5", now), None);
        assert_eq!(parse_retry_after("invalid", now), None);
    }

    #[test]
    fn parse_retry_after_http_date() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let future = now + Duration::from_secs(30);
        let header = httpdate::fmt_http_date(future);
        let parsed = parse_retry_after(&header, now).expect("should parse HTTP-date");
        assert_eq!(parsed, Duration::from_secs(30));

        let past = now - Duration::from_secs(10);
        let past_header = httpdate::fmt_http_date(past);
        assert_eq!(parse_retry_after(&past_header, now), Some(Duration::ZERO));
    }
}
