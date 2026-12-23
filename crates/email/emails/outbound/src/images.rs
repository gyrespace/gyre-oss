//! Fetching the images emails refer to, from the servers of whoever sent
//! them.
//!
//! The address of each image was written by a stranger and the request
//! leaves from inside Gyre's network, so this is the one place where a
//! stranger chooses where Gyre connects. Left unchecked, an email could
//! point an "image" at the database, at another container, or at the cloud
//! provider's metadata service. What stops that:
//!
//! - **Only public addresses.** A host name is resolved by
//!   [`PublicOnlyResolver`], which refuses the name unless every address it
//!   resolves to is a public one, and the connection is made to exactly the
//!   addresses that resolver returned. There is no second lookup that could
//!   answer differently. An address written as numbers is checked directly.
//! - **Only web ports.** `http` on 80 and `https` on 443, nothing else.
//! - **Redirects are checked the same way**, each one, and there may be
//!   only a few.
//! - **No proxy.** A proxy from the environment would do the name lookup
//!   itself, past the resolver, so none is used.
//!
//! What the sender's server learns is that some image was fetched by Gyre.
//! The request carries no cookie, no referrer and nothing from the reader's
//! own request. The response is read up to a size limit and returned as
//! bytes; none of its headers are passed on.

use std::{
    error::Error as StdError,
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};

use anyhow::Context;
use emails_core::{
    images::{ImageError, ImageUrl, MAX_IMAGE_BYTES},
    ports::ImageFetcher,
};
use reqwest::{
    StatusCode, Url,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{ACCEPT, HeaderMap, HeaderValue},
    redirect,
};

#[cfg(test)]
mod test;

/// How the fetcher names itself to the servers it asks. It says a mail
/// image proxy is asking, as other mail services' proxies do, and nothing
/// else: not which service, so a sender cannot tell where the reader keeps
/// their mail.
const USER_AGENT: &str = "Mozilla/5.0 (compatible; MailImageProxy)";

/// How long connecting to a server may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);

/// How long one image may take from request to last byte. Shorter than the
/// API's own request timeout, so a slow server costs the reader a missing
/// image and not a failed request.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

/// How many redirects are followed before giving up.
const MAX_REDIRECTS: usize = 3;

/// A rule that stopped a fetch. The text names the rule and never the
/// address, so it is safe to log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    NotHttp,
    Credentials,
    Port,
    NoHost,
    PrivateAddress,
    TooManyRedirects,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotHttp => "it is not an http or https address",
            Self::Credentials => "it carries a user name or password",
            Self::Port => "it names a port other than the web's",
            Self::NoHost => "it names no host",
            Self::PrivateAddress => "it leads to an address that is not on the public internet",
            Self::TooManyRedirects => "it redirects too many times",
        })
    }
}

impl StdError for Refusal {}

impl From<Refusal> for ImageError {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal.to_string())
    }
}

/// Which connections are allowed. Production uses [`Rules::PUBLIC_WEB`];
/// the tests swap in rules that let them reach a server on this machine.
#[derive(Debug, Clone, Copy)]
struct Rules {
    /// Whether an address may be connected to.
    allows: fn(IpAddr) -> bool,
    /// Whether a port other than the scheme's own may be named.
    any_port: bool,
}

impl Rules {
    const PUBLIC_WEB: Self = Self {
        allows: is_public,
        any_port: false,
    };
}

/// Whether `address` is on the public internet: not this machine, not a
/// private or link-local network, not a range set aside for anything else.
///
/// Written as a list of what is refused, checked against the IANA special
/// purpose registries. IPv6 is the other way round: only global unicast
/// space is allowed, minus the parts of it that tunnel to IPv4 or are
/// reserved.
fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => is_public_v6(address),
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();

    let refused = a == 0 // "this network"
        || a == 10 // private
        || (a == 100 && (64..=127).contains(&b)) // carrier-grade NAT
        || a == 127 // loopback
        || (a == 169 && b == 254) // link-local, cloud metadata services
        || (a == 172 && (16..=31).contains(&b)) // private
        || (a == 192 && b == 0 && c == 0) // IETF protocol assignments
        || (a == 192 && b == 0 && c == 2) // documentation
        || (a == 192 && b == 88 && c == 99) // 6to4 relay anycast
        || (a == 192 && b == 168) // private
        || (a == 198 && (18..=19).contains(&b)) // benchmarking
        || (a == 198 && b == 51 && c == 100) // documentation
        || (a == 203 && b == 0 && c == 113) // documentation
        || a >= 224; // multicast, reserved, broadcast

    !refused
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    // An IPv4 address in IPv6 clothing is judged as the IPv4 address it is.
    if let Some(mapped) = address.to_ipv4_mapped() {
        return is_public_v4(mapped);
    }

    let [first, second, ..] = address.segments();

    // Global unicast is 2000::/3. Everything outside it is loopback,
    // unspecified, unique-local, link-local, multicast, NAT64 or reserved.
    let global_unicast = first & 0xe000 == 0x2000;

    let refused = !global_unicast
        || (first == 0x2001 && second < 0x0200) // 2001::/23: Teredo, ORCHID, benchmarking
        || (first == 0x2001 && second == 0x0db8) // documentation
        || first == 0x2002 // 6to4: an IPv4 address inside
        || (first == 0x3fff && second < 0x1000); // documentation

    !refused
}

/// Whether `url` may be connected to, as far as the address itself shows.
/// A host name passes here and is judged by [`PublicOnlyResolver`] when it
/// is looked up.
fn check_target(url: &Url, rules: Rules) -> Result<(), Refusal> {
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err(Refusal::NotHttp);
    }

    if !url.username().is_empty() || url.password().is_some() {
        return Err(Refusal::Credentials);
    }

    // `port()` is `None` when the address names the scheme's own port or
    // none at all.
    if url.port().is_some() && !rules.any_port {
        return Err(Refusal::Port);
    }

    let host = url
        .host_str()
        .filter(|host| !host.is_empty())
        .ok_or(Refusal::NoHost)?;

    // The parser has already normalised numeric hosts, so `127.1`,
    // `0x7f000001` and `2130706433` all arrive here as `127.0.0.1`.
    let numeric = host.trim_start_matches('[').trim_end_matches(']');

    match numeric.parse::<IpAddr>() {
        Ok(address) if (rules.allows)(address) => Ok(()),
        Ok(_) => Err(Refusal::PrivateAddress),
        Err(_) => Ok(()),
    }
}

/// Looks host names up and refuses any that leads somewhere private.
///
/// The HTTP client connects to the addresses this returns and to no
/// others, so the address that was checked is the address that is used.
/// A name with even one disallowed address is refused whole: a public
/// server has no reason to also answer from a private address, and an
/// attacker's name server has every reason to mix them.
struct PublicOnlyResolver {
    allows: fn(IpAddr) -> bool,
}

impl Resolve for PublicOnlyResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let allows = self.allows;

        Box::pin(async move {
            let addresses: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();

            if addresses.is_empty() {
                return Err("the name has no address".into());
            }

            if !addresses.iter().all(|address| allows(address.ip())) {
                return Err(Refusal::PrivateAddress.into());
            }

            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

/// The rule that stopped a request, if one did. The HTTP client wraps the
/// resolver's and the redirect policy's errors in its own; this looks
/// through the layers.
fn refusal_in(error: &(dyn StdError + 'static)) -> Option<Refusal> {
    let mut current = Some(error);

    while let Some(error) = current {
        if let Some(refusal) = error.downcast_ref::<Refusal>() {
            return Some(*refusal);
        }

        current = error.source();
    }

    None
}

/// What a failed request means. The address is taken out of the error
/// first: image addresses often identify the person the email was sent to,
/// and errors get logged.
fn failure(error: reqwest::Error) -> ImageError {
    let error = error.without_url();

    match refusal_in(&error) {
        Some(refusal) => refusal.into(),
        None => ImageError::Unavailable(anyhow::Error::new(error)),
    }
}

/// The [`ImageFetcher`] that asks the senders' servers over HTTP.
pub struct HttpImageFetcher {
    client: reqwest::Client,
    rules: Rules,
    max_bytes: usize,
}

impl HttpImageFetcher {
    /// A fetcher that connects only to public web servers.
    pub fn new() -> anyhow::Result<Self> {
        Self::with_rules(Rules::PUBLIC_WEB, MAX_IMAGE_BYTES)
    }

    fn with_rules(rules: Rules, max_bytes: usize) -> anyhow::Result<Self> {
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("image/*"));

        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .default_headers(headers)
            // A proxy would look names up itself, past the resolver below.
            .no_proxy()
            .referer(false)
            .dns_resolver(PublicOnlyResolver {
                allows: rules.allows,
            })
            .redirect(redirect::Policy::custom(move |attempt| {
                if attempt.previous().len() > MAX_REDIRECTS {
                    return attempt.error(Refusal::TooManyRedirects);
                }

                match check_target(attempt.url(), rules) {
                    Ok(()) => attempt.follow(),
                    Err(refusal) => attempt.error(refusal),
                }
            }))
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(FETCH_TIMEOUT)
            .build()
            .context("failed to build the image HTTP client")?;

        Ok(Self {
            client,
            rules,
            max_bytes,
        })
    }
}

impl ImageFetcher for HttpImageFetcher {
    async fn fetch(&self, url: &ImageUrl) -> Result<Vec<u8>, ImageError> {
        let target = Url::parse(url.as_str()).map_err(|_| Refusal::NoHost)?;

        check_target(&target, self.rules)?;

        let mut response = self.client.get(target).send().await.map_err(failure)?;

        if response.status() != StatusCode::OK {
            return Err(ImageError::Unavailable(anyhow::anyhow!(
                "the server answered {}",
                response.status()
            )));
        }

        let too_large =
            |length: u64| usize::try_from(length).map_or(true, |length| length > self.max_bytes);

        // The server's word for the size saves reading something that is
        // sure to be dropped. It is only a hint, so the count below is what
        // enforces the limit.
        if response.content_length().is_some_and(too_large) {
            return Err(ImageError::TooLarge);
        }

        let mut bytes = Vec::new();

        while let Some(chunk) = response.chunk().await.map_err(failure)? {
            if bytes.len() + chunk.len() > self.max_bytes {
                return Err(ImageError::TooLarge);
            }

            bytes.extend_from_slice(&chunk);
        }

        Ok(bytes)
    }
}
