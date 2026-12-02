use super::KernelError;

const HEX: &[u8; 16] = b"0123456789abcdef";

/// Produce the versioned, length-delimited preimage for the host SHA-256 primitive.
pub fn smart_context_scope_preimage(fields: [&str; 5]) -> Result<Vec<u8>, KernelError> {
    let capacity = fields
        .iter()
        .try_fold(
            b"prodex-smart-context-scope-v1\0".len() + 5 * 8,
            |size, field| size.checked_add(field.len()),
        )
        .ok_or(KernelError::InvalidInput)?;
    let mut output = Vec::with_capacity(capacity);
    output.extend_from_slice(b"prodex-smart-context-scope-v1\0");
    for field in fields {
        let byte_length = u64::try_from(field.len()).map_err(|_| KernelError::InvalidInput)?;
        output.extend_from_slice(&byte_length.to_be_bytes());
        output.extend_from_slice(field.as_bytes());
    }
    Ok(output)
}

/// Encode a SHA-256 digest as the stable `scscope1:` identifier.
pub fn smart_context_scope_digest_text(digest: &[u8; 32]) -> Result<String, KernelError> {
    Ok(format!("scscope1:{}", lower_hex(digest)))
}

/// Parse the persisted `scscope1:` identifier and normalize its hex to lowercase.
pub fn smart_context_scope_parse(value: &str) -> Result<Option<String>, KernelError> {
    if value.len() != 73 || !value.starts_with("scscope1:") {
        return Ok(None);
    }
    let hex = &value[9..];
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(None);
    }
    Ok(Some(format!("scscope1:{}", hex.to_ascii_lowercase())))
}

/// Produce the legacy platform-width overflow record preimage.
pub fn smart_context_static_overflow_preimage(
    id: &str,
    content_hash: &str,
    byte_len: usize,
) -> Result<Vec<u8>, KernelError> {
    let capacity = id
        .len()
        .checked_add(content_hash.len())
        .and_then(|value| value.checked_add(2 + size_of::<usize>()))
        .ok_or(KernelError::InvalidInput)?;
    let mut output = Vec::with_capacity(capacity);
    output.extend_from_slice(id.as_bytes());
    output.push(0);
    output.extend_from_slice(content_hash.as_bytes());
    output.push(0);
    output.extend_from_slice(&byte_len.to_le_bytes());
    Ok(output)
}

/// Add a SHA-256 result into the rolling overflow checksum byte by byte.
pub fn smart_context_static_overflow_accumulate(
    aggregate: &[u8; 32],
    sha256_digest: &[u8; 32],
) -> Result<[u8; 32], KernelError> {
    Ok(std::array::from_fn(|index| {
        aggregate[index].wrapping_add(sha256_digest[index])
    }))
}

/// Render a static-context digest as lowercase hex, with the prompt-cache prefix when requested.
pub fn smart_context_static_digest_text(
    digest: &[u8; 32],
    prompt_cache_prefix: bool,
) -> Result<String, KernelError> {
    let digest = lower_hex(digest);
    Ok(if prompt_cache_prefix {
        format!("scpc2:{digest}")
    } else {
        digest
    })
}

/// Render the stable static-context overflow/truncation metadata line.
pub fn smart_context_static_truncation_line(
    item_count: usize,
    total_bytes: usize,
    overflow_hash: &str,
) -> Result<String, KernelError> {
    if overflow_hash.len() != 64
        || !overflow_hash
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(KernelError::InvalidInput);
    }
    Ok(format!(
        "psc static fingerprint truncated {item_count} {total_bytes} {overflow_hash}\n"
    ))
}

fn lower_hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(char::from(HEX[(byte >> 4) as usize]));
        output.push(char::from(HEX[(byte & 0x0f) as usize]));
    }
    output
}
