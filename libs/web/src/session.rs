use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cookie {
    name: String,
    value: String,
    domain: String,
}

impl Cookie {
    pub fn new(name: &str, value: &str, domain: &str) -> Self {
        Self {
            name: name.to_owned(),
            value: value.to_owned(),
            domain: domain.to_owned(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn domain(&self) -> &str {
        &self.domain
    }
}

#[derive(Debug, Default)]
struct Jar {
    cookies: BTreeMap<String, Cookie>,
}

#[derive(Debug)]
pub struct Session {
    user_agent: String,
    jar: Mutex<Jar>,
}

impl Session {
    pub fn new(user_agent: String) -> Self {
        Self {
            user_agent,
            jar: Mutex::new(Jar::default()),
        }
    }

    pub fn user_agent(&self) -> &str {
        &self.user_agent
    }

    pub fn set(&self, name: &str, value: &str, domain: &str) {
        let mut jar = self.jar();

        jar.cookies.insert(name.to_owned(), Cookie::new(name, value, domain));
    }

    pub fn absorb(&self, host: &str, set_cookie: &str) {
        let mut pair = set_cookie.split(';');
        let Some(cookie) = pair.next() else {
            return;
        };

        let Some((name, value)) = cookie.split_once('=') else {
            return;
        };

        let domain = pair
            .filter_map(|attribute| attribute.trim().split_once('='))
            .find(|(attribute, _)| attribute.eq_ignore_ascii_case("domain"))
            .map(|(_, value)| value.trim().trim_start_matches('.'))
            .unwrap_or(host);

        self.set(name.trim(), value.trim(), domain);
    }

    pub fn cookie_header(&self, host: &str) -> Option<String> {
        let sent = self
            .jar()
            .cookies
            .values()
            .filter(|cookie| cookie.domain() == host || host.ends_with(cookie.domain()))
            .map(|cookie| format!("{}={}", cookie.name(), cookie.value()))
            .collect::<Vec<_>>();

        if sent.is_empty() {
            return None;
        }

        Some(sent.join("; "))
    }

    pub fn cookies(&self) -> Vec<Cookie> {
        self.jar().cookies.values().cloned().collect()
    }

    fn jar(&self) -> MutexGuard<'_, Jar> {
        self.jar.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cookie_a_page_sets_is_sent_back_on_the_pages_after_it() {
        let session = Session::new("Chrome".to_owned());

        session.absorb(
            "carswitch.com",
            "x-country=uae; Path=/; Secure; SameSite=strict",
        );

        assert_eq!(
            session.cookie_header("carswitch.com").unwrap(),
            "x-country=uae"
        );
    }

    #[test]
    fn a_token_from_the_wall_is_kept_for_its_domain_only() {
        let session = Session::new("Chrome".to_owned());

        session.set("aws-waf-token", "token", "carswitch.com");

        assert_eq!(
            session.cookie_header("carswitch.com").unwrap(),
            "aws-waf-token=token"
        );
        assert_eq!(session.cookie_header("example.com"), None);
    }

    #[test]
    fn two_cookies_are_sent_in_one_header() {
        let session = Session::new("Chrome".to_owned());

        session.absorb("carswitch.com", "x-client=laptop_website; Path=/");
        session.absorb("carswitch.com", "x-language=en; Path=/");

        assert_eq!(
            session.cookie_header("carswitch.com").unwrap(),
            "x-client=laptop_website; x-language=en"
        );
    }
}
