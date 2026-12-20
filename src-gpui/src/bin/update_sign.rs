// Update artifact signer for CI.
//
// Reads the base64-encoded minisign secret key and its password from the
// GLACIER_EQ_SIGNING_PRIVATE_KEY / GLACIER_EQ_SIGNING_PRIVATE_KEY_PASSWORD
// environment variables, signs the file given as the first argument, and
// writes <file>.sig containing the base64-encoded signature box — the same
// format the in-app updater verifies. Only built when the signer feature
// is enabled; release builds never include it.

use base64::Engine as _;
use minisign::{SecretKey, SecretKeyBox};

fn load_secret_key(encoded: &str, password: &str) -> Result<SecretKey, String> {
    let password = if password.is_empty() {
        None
    } else {
        Some(password.to_string())
    };
    let compact: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
    // Preferred form: the environment value is base64 describing the
    // secret key file text, as produced by key generation tools.
    if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(compact.as_bytes())
        && let Ok(text) = String::from_utf8(decoded)
        && let Ok(key_box) = SecretKeyBox::from_string(&text)
        && let Ok(key) = key_box.into_secret_key(password.clone())
    {
        return Ok(key);
    }
    // Fallback: the environment value is the secret key file text itself.
    let key_box = SecretKeyBox::from_string(encoded)
        .map_err(|error| format!("could not parse the update signing key: {error}"))?;
    key_box
        .into_secret_key(password)
        .map_err(|error| format!("could not unlock the update signing key: {error}"))
}

fn main() {
    let path = match std::env::args().nth(1) {
        Some(path) => path,
        None => {
            eprintln!("usage: glacier-eq-update-sign <file>");
            std::process::exit(2);
        }
    };
    let encoded = std::env::var("GLACIER_EQ_SIGNING_PRIVATE_KEY").unwrap_or_default();
    if encoded.trim().is_empty() {
        eprintln!("GLACIER_EQ_SIGNING_PRIVATE_KEY is not set");
        std::process::exit(1);
    }
    let password = std::env::var("GLACIER_EQ_SIGNING_PRIVATE_KEY_PASSWORD").unwrap_or_default();
    let secret_key = match load_secret_key(&encoded, &password) {
        Ok(key) => key,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    };
    let file_name = std::path::Path::new(&path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("artifact")
        .to_string();
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let trusted_comment = format!("timestamp:{timestamp}\tfile:{file_name}");
    let mut file = match std::fs::File::open(&path) {
        Ok(file) => file,
        Err(error) => {
            eprintln!("could not open {path}: {error}");
            std::process::exit(1);
        }
    };
    let signature_box =
        match minisign::sign(None, &secret_key, &mut file, Some(&trusted_comment), None) {
            Ok(signature_box) => signature_box,
            Err(error) => {
                eprintln!("signing failed: {error}");
                std::process::exit(1);
            }
        };
    let encoded_sig =
        base64::engine::general_purpose::STANDARD.encode(signature_box.into_string().as_bytes());
    let sig_path = format!("{path}.sig");
    if let Err(error) = std::fs::write(&sig_path, encoded_sig) {
        eprintln!("could not write {sig_path}: {error}");
        std::process::exit(1);
    }
}
