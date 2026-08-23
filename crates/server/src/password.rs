use bcrypt::{BcryptError, DEFAULT_COST, hash, verify};

pub fn hash_password(password: &str) -> Result<String, BcryptError> {
    let password_hash = hash(password, DEFAULT_COST)?.to_string();

    Ok(password_hash)
}

pub fn verify_password(stored_hash: &str, password_from_login: &str) -> Result<bool, BcryptError> {
    verify(password_from_login, stored_hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_produces_a_non_empty_bcrypt_string() {
        let hash = hash_password("secret").expect("hash_password should not fail");
        assert!(hash.starts_with("$2b$"), "expected a bcrypt hash prefix");
        assert!(!hash.is_empty());
    }

    #[test]
    fn verify_returns_true_for_correct_password() {
        let hash = hash_password("hunter2").unwrap();
        assert!(
            verify_password(&hash, "hunter2").unwrap(),
            "correct password must verify to true"
        );
    }

    #[test]
    fn verify_returns_false_for_wrong_password() {
        let hash = hash_password("hunter2").unwrap();
        assert!(
            !verify_password(&hash, "wrong_password").unwrap(),
            "wrong password must verify to false"
        );
    }

    #[test]
    fn two_hashes_of_same_password_are_different() {
        // bcrypt salts are random — identical inputs must never produce identical hashes
        let h1 = hash_password("same").unwrap();
        let h2 = hash_password("same").unwrap();
        assert_ne!(h1, h2, "bcrypt must produce unique salted hashes each time");
    }

    #[test]
    fn verify_accepts_hash_produced_by_hash_password() {
        // round-trip: hash then verify with same password
        let password = "p@ssw0rd!";
        let hash = hash_password(password).unwrap();
        assert!(verify_password(&hash, password).unwrap());
    }
}
