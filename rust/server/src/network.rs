use navigator_core::{bad, settings::Environment, Result};
use reqwest::{Client, ClientBuilder, Proxy, Url};

pub(crate) fn client(environment: &Environment) -> Result<ClientBuilder> {
    #[cfg(feature = "test-runner")]
    if crate::fake::runner().is_some() {
        return Ok(Client::builder().no_proxy());
    }

    let mut builder = Client::builder().no_proxy();
    let variables = environment.vars();
    let proxy_value = |name: &str| {
        variables
            .get(&name.to_ascii_lowercase())
            .or_else(|| {
                if name == "HTTP_PROXY" && variables.contains_key("REQUEST_METHOD") {
                    None
                } else {
                    variables
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(name))
                        .map(|(_, v)| v)
                }
            })
            .filter(|v| !v.is_empty())
    };
    let bypass: Vec<_> = proxy_value("NO_PROXY")
        .into_iter()
        .flat_map(|value| value.split(',').map(str::trim))
        .filter(|host| !host.is_empty())
        .collect();
    if !bypass.contains(&"*") {
        let bypass: Vec<_> = bypass.into_iter().filter_map(Bypass::parse).collect();
        let parse = |name| -> Result<Option<Url>> {
            proxy_value(name)
                .map(|value| {
                    let url = if value.contains("://") {
                        value.clone()
                    } else {
                        format!("http://{value}")
                    };
                    let url = Url::parse(&url).map_err(|_| bad("Invalid HTTP proxy URL"))?;
                    Proxy::all(url.clone()).map_err(|_| bad("Invalid HTTP proxy URL"))?;
                    Ok(url)
                })
                .transpose()
        };
        let http = parse("HTTP_PROXY")?;
        let https = parse("HTTPS_PROXY")?;
        let all = parse("ALL_PROXY")?;
        if http.is_some() || https.is_some() || all.is_some() {
            builder = builder.proxy(Proxy::custom(move |url: &Url| {
                if bypass.iter().any(|pattern| pattern.matches(url)) {
                    return None;
                }
                match url.scheme() {
                    "http" => http.as_ref().or(all.as_ref()),
                    "https" => https.as_ref().or(all.as_ref()),
                    _ => all.as_ref(),
                }
                .cloned()
            }));
        }
    }

    if let Some(path) = environment.var("SSL_CERT_FILE").filter(|p| !p.is_empty()) {
        let invalid = || bad("Cannot load the SSL_CERT_FILE certificate bundle");
        let bundle = std::fs::read(path).map_err(|_| invalid())?;
        let certificates = reqwest::Certificate::from_pem_bundle(&bundle).map_err(|_| invalid())?;
        if certificates.is_empty() {
            return Err(invalid());
        }
        builder = builder.tls_built_in_root_certs(false);
        for certificate in certificates {
            builder = builder.add_root_certificate(certificate);
        }
    }
    Ok(builder)
}

struct Bypass {
    scheme: Option<String>,
    host: String,
    port: Option<u16>,
    exact: bool,
    subdomains_only: bool,
}
impl Bypass {
    fn parse(value: &str) -> Option<Self> {
        let explicit = value.contains("://");
        let url = if explicit {
            Url::parse(value).ok()?
        } else if value
            .split('/')
            .next()?
            .parse::<std::net::Ipv6Addr>()
            .is_ok()
        {
            Url::parse(&format!("http://[{}]", value.split('/').next()?)).ok()?
        } else {
            Url::parse(&format!("http://{value}")).ok()?
        };
        let host = url.host_str().unwrap_or("");
        let exact = explicit
            || host.eq_ignore_ascii_case("localhost")
            || host.starts_with('[')
            || host.parse::<std::net::Ipv4Addr>().is_ok();
        let subdomains_only = host.starts_with("*.") || (!explicit && host.starts_with('.'));
        let wildcard = host.starts_with('*') && host != "*";
        let scheme = explicit
            .then(|| url.scheme())
            .filter(|s| *s != "all")
            .map(str::to_owned);
        let host = host
            .trim_start_matches('*')
            .trim_start_matches('.')
            .to_lowercase();
        let authority = value.split('/').next()?;
        let port = url.port().or_else(|| {
            (!explicit
                && authority.ends_with(":80")
                && authority.parse::<std::net::Ipv6Addr>().is_err())
            .then_some(80)
        });
        Some(Self {
            scheme,
            host,
            port,
            exact: exact && !wildcard,
            subdomains_only,
        })
    }

    fn matches(&self, url: &Url) -> bool {
        if self
            .scheme
            .as_deref()
            .is_some_and(|scheme| url.scheme() != scheme)
            || self.port.is_some_and(|port| url.port() != Some(port))
        {
            return false;
        }
        let Some(host) = url.host_str() else {
            return false;
        };
        self.host.is_empty()
            || (!self.subdomains_only && host == self.host)
            || (!self.exact
                && host
                    .strip_suffix(&self.host)
                    .is_some_and(|prefix| prefix.ends_with('.')))
    }
}
