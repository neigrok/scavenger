use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::serde::rfc3339;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cookie {
    name: String,
    value: String,
    domain: String,
    // none when the site named no end
    #[serde(default, with = "rfc3339::option")]
    expires_at: Option<OffsetDateTime>,
}

impl Cookie {
    pub fn new(name: &str, value: &str, domain: &str) -> Self {
        Self {
            name: name.to_owned(),
            value: value.to_owned(),
            domain: domain.to_owned(),
            expires_at: None,
        }
    }

    pub fn with_expires_at(self, expires_at: Option<OffsetDateTime>) -> Self {
        Self { expires_at, ..self }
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

    pub fn expires_at(&self) -> Option<OffsetDateTime> {
        self.expires_at
    }

    pub fn is_alive(&self, now: OffsetDateTime) -> bool {
        self.expires_at.is_none_or(|expires_at| now < expires_at)
    }
}

#[derive(Debug, Default)]
struct Jar {
    cookies: BTreeMap<String, Cookie>,
}

// who a site takes the finder for: the browser it names itself as, and the cookies the site gave it. A cookie is sent
// back for as long as the site said it lives, and not after: a guard may hang up on one that has run out
#[derive(Debug)]
pub struct Session {
    user_agent: String,
    jar: Mutex<Jar>,
}

impl Session {
    pub fn new(user_agent: &str) -> Self {
        Self {
            user_agent: user_agent.to_owned(),
            jar: Mutex::new(Jar::default()),
        }
    }

    // the session a run before left in the file, or a new one when it left none that reads
    pub fn resumed(path: &Path, user_agent: &str) -> Self {
        let session = Self::new(user_agent);
        let Ok(text) = std::fs::read_to_string(path) else {
            return session;
        };
        let Ok(cookies) = serde_json::from_str::<Vec<Cookie>>(&text) else {
            return session;
        };

        for cookie in cookies {
            session.keep(cookie);
        }

        session
    }

    pub fn save(&self, path: &Path, now: OffsetDateTime) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let text = serde_json::to_string_pretty(&self.cookies(now)).map_err(io::Error::other)?;

        std::fs::write(path, text)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }

        Ok(())
    }

    pub fn user_agent(&self) -> &str {
        &self.user_agent
    }

    pub fn keep(&self, cookie: Cookie) {
        self.jar().cookies.insert(cookie.name().to_owned(), cookie);
    }

    // a set-cookie header of an answer, as of when it came
    pub fn absorb(&self, host: &str, set_cookie: &str, now: OffsetDateTime) {
        let Ok(set) = cookie::Cookie::parse(set_cookie) else {
            return;
        };

        // how long it lives is counted from now, and goes before a date, which the site's clock wrote
        let expires_at = match set.max_age() {
            Some(age) => now.checked_add(age),
            None => set.expires_datetime(),
        };
        let cookie = Cookie::new(set.name(), set.value(), set.domain().unwrap_or(host));

        self.keep(cookie.with_expires_at(expires_at));
    }

    // a new browser has no cookies
    pub fn forget(&self) {
        self.jar().cookies.clear();
    }

    pub fn cookie_header(&self, host: &str, now: OffsetDateTime) -> Option<String> {
        let sent = self
            .cookies(now)
            .iter()
            .filter(|cookie| host.ends_with(cookie.domain()))
            .map(|cookie| format!("{}={}", cookie.name(), cookie.value()))
            .collect::<Vec<_>>();

        if sent.is_empty() {
            return None;
        }

        Some(sent.join("; "))
    }

    // those that live still
    pub fn cookies(&self, now: OffsetDateTime) -> Vec<Cookie> {
        self.jar().cookies.values().filter(|cookie| cookie.is_alive(now)).cloned().collect()
    }

    fn jar(&self) -> MutexGuard<'_, Jar> {
        self.jar.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn a_cookie_is_sent_to_its_own_site_until_it_runs_out() {
        let session = Session::new("Chrome");
        let noon = datetime!(2026-01-01 12:00 UTC);

        // an end in a date of either kind, an end in seconds that goes before its date, none at all, and one taken back
        for set_cookie in [
            "guest=1; Path=/; Domain=example.com; Expires=Fri, 01 Jan 2027 12:00:00 GMT",
            "place=dubai; expires=Thu, 01-Jan-2026 13:00:00 GMT; path=/; domain=example.com; secure",
            "guard=a=b; Domain=.example.com; Expires=Fri, 01 Jan 2027 12:00:00 GMT; Max-Age=7200",
            "language=en; Path=/",
            "old=1; Domain=.example.com; Max-Age=0",
        ] {
            session.absorb("www.example.com", set_cookie, noon);
        }

        let sent = [0, 1, 2, 24 * 365].map(|hours| {
            session.cookie_header("www.example.com", noon + time::Duration::hours(hours))
        });

        assert_eq!(
            sent,
            [
                "guard=a=b; guest=1; language=en; place=dubai",
                "guard=a=b; guest=1; language=en",
                "guest=1; language=en",
                "language=en",
            ]
            .map(|cookies| Some(cookies.to_owned()))
        );
        assert_eq!(session.cookie_header("example.org", noon), None);
    }

    #[test]
    fn a_session_is_resumed_with_the_cookies_that_live_still() {
        let path =
            std::env::temp_dir().join(format!("scavenger-session-{}.json", std::process::id()));
        let noon = datetime!(2026-01-01 12:00 UTC);
        let session = Session::new("Chrome");

        session.absorb("example.com", "guest=1; Max-Age=86400", noon);
        session.absorb("example.com", "guard=2; Max-Age=7200", noon);
        session.save(&path, noon).unwrap();

        let resumed = Session::resumed(&path, "Chrome");
        let _ = std::fs::remove_file(&path);

        assert_eq!(
            resumed.cookie_header("example.com", noon + time::Duration::hours(3)).unwrap(),
            "guest=1"
        );
    }

    // as the finders wrote it before they kept how long a cookie lives
    #[test]
    fn a_jar_that_names_no_ends_is_resumed_too() {
        let path =
            std::env::temp_dir().join(format!("scavenger-old-session-{}.json", std::process::id()));
        let noon = datetime!(2026-01-01 12:00 UTC);

        std::fs::write(
            &path,
            r#"[{"name":"guest","value":"1","domain":"example.com"}]"#,
        )
        .unwrap();

        let resumed = Session::resumed(&path, "Chrome");
        let _ = std::fs::remove_file(&path);

        assert_eq!(
            resumed.cookie_header("example.com", noon).unwrap(),
            "guest=1"
        );
    }
}
