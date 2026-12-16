use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use web::session::Session;

#[derive(Serialize, Deserialize)]
struct Stored {
    name: String,
    value: String,
    domain: String,
}

pub fn load(path: &Path, user_agent: &str) -> Session {
    let session = Session::new(user_agent.to_owned());
    let Ok(text) = std::fs::read_to_string(path) else {
        return session;
    };
    let Ok(cookies) = serde_json::from_str::<Vec<Stored>>(&text) else {
        return session;
    };

    for cookie in cookies {
        session.set(&cookie.name, &cookie.value, &cookie.domain);
    }

    session
}

pub fn save(path: &Path, session: &Session) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let cookies = session
        .cookies()
        .iter()
        .map(|cookie| Stored {
            name: cookie.name().to_owned(),
            value: cookie.value().to_owned(),
            domain: cookie.domain().to_owned(),
        })
        .collect::<Vec<_>>();

    let text = serde_json::to_string_pretty(&cookies).map_err(io::Error::other)?;

    std::fs::write(path, text)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_jar_is_read_back_with_its_cookies() {
        let path = std::env::temp_dir().join(format!(
            "scavenger-amazon-cookies-{}.json",
            std::process::id()
        ));
        let session = Session::new("Chrome".to_owned());

        session.set("session-id", "702-1", "amazon.ae");
        save(&path, &session).unwrap();

        let loaded = load(&path, "Chrome");
        let _ = std::fs::remove_file(&path);

        assert_eq!(
            loaded.cookie_header("amazon.ae").unwrap(),
            "session-id=702-1"
        );
    }
}
