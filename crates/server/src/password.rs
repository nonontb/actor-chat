use bcrypt::{BcryptError, DEFAULT_COST, hash, verify};

pub fn hash_password(password: &str) -> Result<String, BcryptError> {
    let password_hash = hash(password, DEFAULT_COST)?.to_string();

    Ok(password_hash)
}

pub fn verify_password(stored_hash: &str, password_from_login: &str) -> Result<bool, BcryptError> {
    verify(password_from_login, stored_hash)
}
