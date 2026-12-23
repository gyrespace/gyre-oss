use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Body,
    extract::State,
    http::{
        HeaderMap, StatusCode,
        header::{CONTENT_TYPE, LOCATION},
    },
    response::{IntoResponse, Response},
    routing::get,
};

use super::*;

const A_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";

/// Rules for the tests: this machine only, on whatever port the test
/// server got. Production never uses these.
const THIS_MACHINE: Rules = Rules {
    allows: |address| address.is_loopback(),
    any_port: true,
};

fn url(raw: &str) -> anyhow::Result<ImageUrl> {
    ImageUrl::parse(raw).ok_or_else(|| anyhow::anyhow!("{raw:?} is not an image address"))
}

/// A stand-in for a sender's server. Records the headers of every request.
#[derive(Clone, Default)]
struct Sender {
    requests: Arc<Mutex<Vec<HeaderMap>>>,
}

impl Sender {
    fn record(&self, headers: HeaderMap) {
        if let Ok(mut requests) = self.requests.lock() {
            requests.push(headers);
        }
    }

    fn requests(&self) -> anyhow::Result<Vec<HeaderMap>> {
        Ok(self
            .requests
            .lock()
            .map_err(|_| anyhow::anyhow!("test lock poisoned"))?
            .clone())
    }
}

async fn image(State(sender): State<Sender>, headers: HeaderMap) -> Response {
    sender.record(headers);

    ([(CONTENT_TYPE, "image/png")], A_PNG).into_response()
}

/// A page that calls itself an image.
async fn lying(State(sender): State<Sender>, headers: HeaderMap) -> Response {
    sender.record(headers);

    ([(CONTENT_TYPE, "image/png")], "<script>alert(1)</script>").into_response()
}

async fn missing() -> StatusCode {
    StatusCode::NOT_FOUND
}

/// 64 bytes, with their length announced.
async fn large() -> Response {
    vec![0u8; 64].into_response()
}

/// 64 bytes in pieces, with no length announced.
async fn large_unannounced() -> Response {
    let pieces = (0..8).map(|_| Ok::<_, std::io::Error>(vec![0u8; 8]));

    Body::from_stream(futures_util::stream::iter(pieces)).into_response()
}

fn redirect_to(location: &'static str) -> Response {
    (StatusCode::FOUND, [(LOCATION, location)]).into_response()
}

async fn serve() -> anyhow::Result<(String, Sender)> {
    let sender = Sender::default();
    let app = Router::new()
        .route("/logo.png", get(image))
        .route("/lying.png", get(lying))
        .route("/missing.png", get(missing))
        .route("/large.png", get(large))
        .route("/large-unannounced.png", get(large_unannounced))
        .route("/moved.png", get(|| async { redirect_to("/logo.png") }))
        .route(
            "/to-private-network.png",
            get(|| async { redirect_to("http://10.0.0.1/admin") }),
        )
        .route(
            "/to-metadata.png",
            get(|| async { redirect_to("http://169.254.169.254/latest/meta-data/") }),
        )
        .route(
            "/to-a-file.png",
            get(|| async { redirect_to("file:///etc/passwd") }),
        )
        .route(
            "/forever.png",
            get(|| async { redirect_to("/forever.png") }),
        )
        .with_state(sender.clone());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;

    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    Ok((format!("http://{address}"), sender))
}

fn local_fetcher() -> anyhow::Result<HttpImageFetcher> {
    HttpImageFetcher::with_rules(THIS_MACHINE, MAX_IMAGE_BYTES)
}

// ---- Which addresses are public -------------------------------------------------

#[test]
fn private_and_special_addresses_are_not_public() -> anyhow::Result<()> {
    for address in [
        // This machine.
        "127.0.0.1",
        "127.255.255.254",
        "0.0.0.0",
        "0.1.2.3",
        "::1",
        "::",
        // Private networks, where the database and the other containers are.
        "10.0.0.1",
        "10.255.255.255",
        "172.16.0.1",
        "172.31.255.255",
        "192.168.0.1",
        "192.168.255.255",
        "fc00::1",
        "fd12:3456:789a::1",
        // Link-local, which is where cloud metadata services answer.
        "169.254.169.254",
        "169.254.0.1",
        "fe80::1",
        // Carrier-grade NAT, also used inside some clouds.
        "100.64.0.1",
        "100.127.255.255",
        // Set aside: protocol assignments, documentation, benchmarking.
        "192.0.0.1",
        "192.0.2.1",
        "192.88.99.1",
        "198.18.0.1",
        "198.19.255.255",
        "198.51.100.1",
        "203.0.113.1",
        "2001:db8::1",
        "3fff::1",
        // Multicast, reserved, broadcast.
        "224.0.0.1",
        "239.255.255.255",
        "240.0.0.1",
        "255.255.255.255",
        "ff02::1",
        // IPv4 addresses reached through IPv6 forms.
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "::ffff:169.254.169.254",
        "64:ff9b::7f00:1",
        "2002:7f00:1::1",
        "2001::1",
        // Site-local, long deprecated.
        "fec0::1",
    ] {
        let parsed: IpAddr = address.parse()?;
        assert!(!is_public(parsed), "{address} counted as public");
    }
    Ok(())
}

#[test]
fn ordinary_internet_addresses_are_public() -> anyhow::Result<()> {
    for address in [
        "1.1.1.1",
        "8.8.8.8",
        "93.184.216.34",
        "100.63.255.255",
        "100.128.0.1",
        "172.15.255.255",
        "172.32.0.1",
        "192.167.255.255",
        "192.169.0.1",
        "198.17.255.255",
        "198.20.0.1",
        "223.255.255.255",
        "2606:4700:4700::1111",
        "2001:4860:4860::8888",
        "2a00:1450:4001::1",
        "::ffff:8.8.8.8",
    ] {
        let parsed: IpAddr = address.parse()?;
        assert!(is_public(parsed), "{address} counted as private");
    }
    Ok(())
}

// ---- Which addresses may be asked ---------------------------------------------------

fn refusal_for(address: &str) -> anyhow::Result<Option<Refusal>> {
    Ok(check_target(&Url::parse(address)?, Rules::PUBLIC_WEB).err())
}

#[test]
fn a_public_web_address_may_be_asked() -> anyhow::Result<()> {
    for address in [
        "https://cdn.example/logo.png",
        "http://cdn.example/logo.png?id=1",
        "https://cdn.example:443/logo.png",
        "http://cdn.example:80/logo.png",
        "https://93.184.216.34/logo.png",
        "https://[2606:4700:4700::1111]/logo.png",
    ] {
        assert_eq!(refusal_for(address)?, None, "{address}");
    }
    Ok(())
}

#[test]
fn a_private_address_is_refused_however_it_is_written() -> anyhow::Result<()> {
    for address in [
        "http://127.0.0.1/",
        "http://127.1/",
        "http://2130706433/",
        "http://0x7f000001/",
        "http://0177.0.0.1/",
        "http://0/",
        "http://[::1]/",
        "http://[::ffff:127.0.0.1]/",
        "http://[::ffff:7f00:1]/",
        "http://10.0.0.1/",
        "http://192.168.1.1/",
        "http://169.254.169.254/latest/meta-data/",
        "http://[fd00::1]/",
        "http://[fe80::1]/",
    ] {
        assert_eq!(
            refusal_for(address)?,
            Some(Refusal::PrivateAddress),
            "{address}"
        );
    }
    Ok(())
}

#[test]
fn other_ports_schemes_and_credentials_are_refused() -> anyhow::Result<()> {
    for (address, refusal) in [
        ("https://cdn.example:8443/logo.png", Refusal::Port),
        ("http://cdn.example:5432/", Refusal::Port),
        ("http://cdn.example:443/", Refusal::Port),
        ("https://cdn.example:80/", Refusal::Port),
        ("ftp://cdn.example/logo.png", Refusal::NotHttp),
        ("file:///etc/passwd", Refusal::NotHttp),
        ("gopher://cdn.example/", Refusal::NotHttp),
        (
            "https://user:secret@cdn.example/logo.png",
            Refusal::Credentials,
        ),
        ("https://user@cdn.example/logo.png", Refusal::Credentials),
    ] {
        assert_eq!(refusal_for(address)?, Some(refusal), "{address}");
    }
    Ok(())
}

// ---- The production fetcher against this machine -------------------------------------

#[tokio::test]
async fn the_production_fetcher_will_not_reach_this_machine() -> anyhow::Result<()> {
    let (base, sender) = serve().await?;
    let port = base.rsplit(':').next().unwrap_or_default();
    let fetcher = HttpImageFetcher::new()?;

    for address in [
        // By number: refused before anything is sent.
        format!("{base}/logo.png"),
        "http://127.0.0.1/logo.png".to_owned(),
        "http://[::1]/logo.png".to_owned(),
        // By name: refused by the resolver, at the moment of the lookup.
        "http://localhost/logo.png".to_owned(),
        format!("http://localhost:{port}/logo.png"),
    ] {
        let result = fetcher.fetch(&url(&address)?).await;

        assert!(
            matches!(result, Err(ImageError::Refused(_))),
            "{address}: {result:?}"
        );
    }

    assert!(sender.requests()?.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_name_that_resolves_to_this_machine_is_refused_by_the_resolver() -> anyhow::Result<()> {
    // Port rules aside, so that this exercises the resolver and nothing
    // else: the address is a name, the name is this machine.
    let (base, sender) = serve().await?;
    let port = base.rsplit(':').next().unwrap_or_default();
    let fetcher = HttpImageFetcher::with_rules(
        Rules {
            allows: is_public,
            any_port: true,
        },
        MAX_IMAGE_BYTES,
    )?;

    let result = fetcher
        .fetch(&url(&format!("http://localhost:{port}/logo.png"))?)
        .await;

    assert!(
        matches!(&result, Err(ImageError::Refused(rule)) if rule.contains("public internet")),
        "{result:?}"
    );
    assert!(sender.requests()?.is_empty());
    Ok(())
}

// ---- Fetching ---------------------------------------------------------------------------

#[tokio::test]
async fn an_image_is_fetched_as_bytes() -> anyhow::Result<()> {
    let (base, _sender) = serve().await?;

    let bytes = local_fetcher()?
        .fetch(&url(&format!("{base}/logo.png"))?)
        .await?;

    assert_eq!(bytes, A_PNG);
    Ok(())
}

#[tokio::test]
async fn the_request_says_nothing_about_the_reader() -> anyhow::Result<()> {
    let (base, sender) = serve().await?;

    local_fetcher()?
        .fetch(&url(&format!("{base}/logo.png"))?)
        .await?;

    let requests = sender.requests()?;
    let [headers] = requests.as_slice() else {
        anyhow::bail!("expected one request, got {}", requests.len());
    };

    let mut names: Vec<&str> = headers.keys().map(|name| name.as_str()).collect();
    names.sort_unstable();

    // Exactly these, and so no cookie, referrer, authorization or
    // forwarded address.
    assert_eq!(names, ["accept", "host", "user-agent"]);
    assert_eq!(headers["accept"], "image/*");
    assert_eq!(headers["user-agent"], USER_AGENT);
    Ok(())
}

#[tokio::test]
async fn whatever_the_server_sends_comes_back_unexamined() -> anyhow::Result<()> {
    // Deciding whether it is an image is the core's job, and it does not
    // take the server's word for it.
    let (base, _sender) = serve().await?;

    let bytes = local_fetcher()?
        .fetch(&url(&format!("{base}/lying.png"))?)
        .await?;

    assert_eq!(bytes, b"<script>alert(1)</script>");
    Ok(())
}

#[tokio::test]
async fn an_answer_other_than_ok_is_unavailable() -> anyhow::Result<()> {
    let (base, _sender) = serve().await?;

    let result = local_fetcher()?
        .fetch(&url(&format!("{base}/missing.png"))?)
        .await;

    assert!(matches!(result, Err(ImageError::Unavailable(_))));
    Ok(())
}

#[tokio::test]
async fn an_image_over_the_limit_is_refused_announced_or_not() -> anyhow::Result<()> {
    let (base, _sender) = serve().await?;
    let fetcher = HttpImageFetcher::with_rules(THIS_MACHINE, 63)?;

    for path in ["/large.png", "/large-unannounced.png"] {
        let result = fetcher.fetch(&url(&format!("{base}{path}"))?).await;

        assert!(matches!(result, Err(ImageError::TooLarge)), "{path}");
    }

    // One byte more room and both fit.
    let fetcher = HttpImageFetcher::with_rules(THIS_MACHINE, 64)?;

    for path in ["/large.png", "/large-unannounced.png"] {
        let bytes = fetcher.fetch(&url(&format!("{base}{path}"))?).await?;

        assert_eq!(bytes.len(), 64, "{path}");
    }
    Ok(())
}

// ---- Redirects --------------------------------------------------------------------------

#[tokio::test]
async fn a_redirect_to_an_allowed_address_is_followed() -> anyhow::Result<()> {
    let (base, _sender) = serve().await?;

    let bytes = local_fetcher()?
        .fetch(&url(&format!("{base}/moved.png"))?)
        .await?;

    assert_eq!(bytes, A_PNG);
    Ok(())
}

#[tokio::test]
async fn a_redirect_somewhere_private_is_refused() -> anyhow::Result<()> {
    let (base, _sender) = serve().await?;
    let fetcher = local_fetcher()?;

    for path in ["/to-private-network.png", "/to-metadata.png"] {
        let result = fetcher.fetch(&url(&format!("{base}{path}"))?).await;

        assert!(
            matches!(result, Err(ImageError::Refused(_))),
            "{path}: {result:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_redirect_to_something_that_is_not_the_web_goes_nowhere() -> anyhow::Result<()> {
    // The HTTP client does not follow it at all, so what comes back is the
    // redirect itself, which is not an image.
    let (base, _sender) = serve().await?;

    let result = local_fetcher()?
        .fetch(&url(&format!("{base}/to-a-file.png"))?)
        .await;

    assert!(result.is_err(), "{result:?}");
    Ok(())
}

#[tokio::test]
async fn endless_redirects_are_given_up_on() -> anyhow::Result<()> {
    let (base, _sender) = serve().await?;

    let result = local_fetcher()?
        .fetch(&url(&format!("{base}/forever.png"))?)
        .await;

    assert!(result.is_err(), "{result:?}");
    Ok(())
}

// ---- What a failure reveals --------------------------------------------------------------

#[tokio::test]
async fn a_failure_does_not_carry_the_address() -> anyhow::Result<()> {
    // A port nothing listens on: bind one, note it, let it go.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    drop(listener);

    let result = local_fetcher()?
        .fetch(&url(&format!(
            "http://127.0.0.1:{port}/open.gif?recipient=ada-lovelace"
        ))?)
        .await;

    let Err(error) = result else {
        anyhow::bail!("fetched from a closed port");
    };
    let shown = format!("{error} {error:?}");

    assert!(matches!(error, ImageError::Unavailable(_)));
    assert!(!shown.contains("ada-lovelace"), "{shown}");
    assert!(!shown.contains("open.gif"), "{shown}");
    Ok(())
}
