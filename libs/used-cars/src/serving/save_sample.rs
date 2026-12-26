use std::path::Path;

use crate::serving::Error;

// a page a site let us read, kept to be looked at
pub fn save_sample(path: &Path, page: &str) -> Result<(), Error> {
    std::fs::write(path, page).map_err(|error| Error::Sample {
        path: path.display().to_string(),
        reason: error.to_string(),
    })?;

    println!(
        "the site let us in: {} bytes in {}",
        page.len(),
        path.display()
    );

    Ok(())
}
