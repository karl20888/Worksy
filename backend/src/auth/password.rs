use bcrypt::{hash, verify, DEFAULT_COST};

pub fn hash_password(plain: &str) -> anyhow::Result<String> {
    Ok(hash(plain, DEFAULT_COST)?)
}

pub fn verify_password(plain: &str, hashed: &str) -> bool {
    verify(plain, hashed).unwrap_or(false)
}
