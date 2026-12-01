use crate::MojoError;

const RTK_PREFIX: &str = "rtk ";

#[derive(Clone, Copy)]
pub(crate) enum ShellRewrite {
    #[cfg(feature = "mojo-provider-constraints")]
    Wrap,
    #[cfg(feature = "mojo-provider-constraints")]
    Prefix,
    #[cfg(feature = "mojo-rich")]
    Gemini,
}

impl ShellRewrite {
    fn uses_quotes(self) -> bool {
        match self {
            #[cfg(feature = "mojo-provider-constraints")]
            Self::Wrap | Self::Prefix => true,
            #[cfg(feature = "mojo-rich")]
            Self::Gemini => false,
        }
    }

    fn segment_position(self, segment: &str) -> Option<usize> {
        match self {
            #[cfg(feature = "mojo-provider-constraints")]
            Self::Wrap | Self::Prefix => quoted_segment_position(segment),
            #[cfg(feature = "mojo-rich")]
            Self::Gemini => gemini_segment_position(segment),
        }
    }
}

#[derive(Default)]
struct Quoting {
    quote: Option<u8>,
    escaped: bool,
}

impl Quoting {
    fn outside(&self) -> bool {
        self.quote.is_none() && !self.escaped
    }

    fn keep(&mut self, byte: u8) -> bool {
        if self.escaped {
            self.escaped = false;
            return true;
        }
        match self.quote {
            Some(quote) if quote == byte => {
                self.quote = None;
                false
            }
            Some(b'\'') => true,
            None if matches!(byte, b'\'' | b'"') => {
                self.quote = Some(byte);
                false
            }
            _ if byte == b'\\' => {
                self.escaped = true;
                false
            }
            _ => true,
        }
    }
}

fn separator_len(bytes: &[u8]) -> usize {
    match bytes {
        [b'&', b'&', ..] | [b'|', b'|', ..] => 2,
        [b';' | b'|' | b'\n', ..] => 1,
        _ => 0,
    }
}

fn first_position(command: &str, mode: ShellRewrite) -> Option<usize> {
    let bytes = command.as_bytes();
    let mut quoting = Quoting::default();
    let mut segment_start = 0;
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        if mode.uses_quotes() {
            let outside = quoting.outside();
            if !quoting.keep(byte) || !outside {
                index += 1;
                continue;
            }
        }
        let separator = separator_len(&bytes[index..]);
        if separator > 0 {
            if let Some(relative) = mode.segment_position(&command[segment_start..index]) {
                return Some(segment_start + relative);
            }
            index += separator;
            segment_start = index;
            continue;
        }

        // Quote escapes consume a byte. The following scan preserves the
        // original codepoint step even when an escape leaves a continuation.
        index += match byte {
            0..=0x7f => 1,
            0x80..=0xdf => 2,
            0xe0..=0xef => 3,
            _ => 4,
        };
    }
    mode.segment_position(&command[segment_start..])
        .map(|relative| segment_start + relative)
}

fn basename(word: &[u8]) -> &[u8] {
    word.rsplit(|&byte| byte == b'/').next().unwrap_or(word)
}

fn env_assignment(word: &[u8]) -> bool {
    let Some(equals) = word.iter().position(|&byte| byte == b'=') else {
        return false;
    };
    if equals == 0 || equals + 1 == word.len() {
        return false;
    }
    let first = word[0];
    (first == b'_' || first.is_ascii_alphabetic())
        && word[1..equals]
            .iter()
            .all(|&byte| byte == b'_' || byte.is_ascii_alphanumeric())
}

fn subcommands(name: &[u8]) -> Option<&'static [&'static [u8]]> {
    Some(match name {
        b"git" => &[b"diff", b"show", b"log", b"status", b"grep", b"blame"],
        b"cargo" => &[b"test", b"build", b"check", b"clippy", b"bench", b"run"],
        b"npm" => &[
            b"test", b"run", b"build", b"install", b"ci", b"update", b"audit",
        ],
        b"yarn" => &[b"test", b"run", b"build", b"install", b"add", b"upgrade"],
        b"pnpm" => &[b"test", b"run", b"build", b"install", b"add", b"update"],
        b"bun" => &[b"test", b"run", b"build", b"install", b"add"],
        b"go" => &[b"test", b"build", b"vet"],
        b"docker" => &[b"build", b"compose", b"logs", b"pull", b"push", b"run"],
        b"kubectl" => &[b"logs", b"describe", b"get", b"events", b"top"],
        b"claw-compactor" => &[b"benchmark"],
        b"pytest" | b"rg" | b"find" | b"ls" | b"tree" | b"echo" => &[],
        _ => return None,
    })
}

fn word_position(segment: &str, word: &str) -> usize {
    word.as_ptr() as usize - segment.as_ptr() as usize
}

#[cfg(feature = "mojo-provider-constraints")]
fn decoded_word<'a>(word: &str, scratch: &'a mut [u8]) -> Option<&'a [u8]> {
    let mut quoting = Quoting::default();
    let mut written = 0;
    for byte in word.bytes() {
        if quoting.keep(byte) {
            *scratch.get_mut(written)? = byte;
            written += 1;
        }
    }
    Some(&scratch[..written])
}

#[cfg(feature = "mojo-provider-constraints")]
fn quoted_segment_position(segment: &str) -> Option<usize> {
    let mut words = segment.split_whitespace();
    let mut scratch = [0_u8; 4096];
    while let Some(word) = words.next() {
        let decoded = decoded_word(word, &mut scratch);
        if env_assignment(decoded.unwrap_or(word.as_bytes())) {
            continue;
        }
        let subcommands = subcommands(basename(decoded?))?;
        let eligible = subcommands.is_empty()
            || words.any(|argument| {
                decoded_word(argument, &mut scratch)
                    .is_some_and(|decoded| subcommands.contains(&decoded))
            });
        return eligible.then(|| word_position(segment, word));
    }
    None
}

#[cfg(feature = "mojo-rich")]
fn gemini_segment_position(segment: &str) -> Option<usize> {
    let mut words = segment.split_whitespace();
    let command = words.find(|word| !env_assignment(word.as_bytes()))?;
    let name = basename(command.as_bytes());
    if name == b"prodex-claw-compactor-auto" {
        return Some(word_position(segment, command));
    }
    if name == b"echo" {
        return None;
    }
    let subcommands = subcommands(name)?;
    let eligible = subcommands.is_empty()
        || words.any(|argument| {
            let argument = argument
                .trim_matches(['"', '\'', '(', ')', '{', '}'])
                .as_bytes();
            subcommands.contains(&argument)
                || (name == b"claw-compactor" && matches!(argument, b"compact" | b"summarize"))
        });
    eligible.then(|| word_position(segment, command))
}

pub(crate) fn rewrite(command: &str, mode: ShellRewrite) -> Result<Option<String>, MojoError> {
    if mode.uses_quotes() && command.len() > 64 * 1024 * 1024 {
        return Err(MojoError::InvalidInput);
    }
    let capacity = command
        .len()
        .checked_add(RTK_PREFIX.len())
        .filter(|&length| i64::try_from(length).is_ok())
        .ok_or(MojoError::InvalidInput)?;
    let Some(index) = first_position(command, mode) else {
        return Ok(None);
    };
    #[cfg(feature = "mojo-provider-constraints")]
    let index = if matches!(mode, ShellRewrite::Prefix) {
        0
    } else {
        index
    };
    let mut output = String::new();
    output
        .try_reserve_exact(capacity)
        .map_err(|_| MojoError::Capacity)?;
    output.push_str(&command[..index]);
    output.push_str(RTK_PREFIX);
    output.push_str(&command[index..]);
    Ok(Some(output))
}
