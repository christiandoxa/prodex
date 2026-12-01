use crate::MojoError;
use crate::json_scan::{MAX_DEPTH, scan_string, scan_value, skip_whitespace};
use crate::rich::DEEPSEEK_KERNEL_MAX_BYTES;

type Result<T> = std::result::Result<T, MojoError>;

fn space(raw: &str) -> &str {
    &raw[raw.len() - skip_whitespace(raw.as_bytes()).len()..]
}

fn value(raw: &str, depth: usize) -> Result<(&str, &str)> {
    let raw = space(raw);
    let tail = scan_value(raw.as_bytes(), depth).ok_or(MojoError::InvalidInput)?;
    let (value, rest) = raw.split_at(raw.len() - tail.len());
    let rest = space(rest);
    if rest.is_empty() {
        return Ok((value, ""));
    }
    let rest = rest.strip_prefix(',').ok_or(MojoError::InvalidInput)?;
    Ok((value, space(rest)))
}

pub(crate) fn members(
    raw: &str,
    depth: usize,
) -> Result<impl Iterator<Item = Result<(&str, &str)>>> {
    let input = raw
        .strip_prefix('{')
        .and_then(|raw| raw.strip_suffix('}'))
        .ok_or(MojoError::InvalidInput)?;
    let mut rest = space(input);
    Ok(std::iter::from_fn(move || {
        let current = std::mem::take(&mut rest);
        if current.is_empty() {
            return None;
        }
        Some((|| {
            let tail = scan_string(current.as_bytes()).ok_or(MojoError::InvalidInput)?;
            let (key, after_key) = current.split_at(current.len() - tail.len());
            let after_colon = space(after_key)
                .strip_prefix(':')
                .ok_or(MojoError::InvalidInput)?;
            let (member, after_member) = value(after_colon, depth)?;
            rest = after_member;
            Ok((key, member))
        })())
    }))
}

fn entries(raw: &str, depth: usize) -> Result<impl Iterator<Item = Result<&str>>> {
    let input = raw
        .strip_prefix('[')
        .and_then(|raw| raw.strip_suffix(']'))
        .ok_or(MojoError::InvalidInput)?;
    let mut rest = space(input);
    Ok(std::iter::from_fn(move || {
        let current = std::mem::take(&mut rest);
        if current.is_empty() {
            return None;
        }
        Some(value(current, depth).map(|(item, tail)| {
            rest = tail;
            item
        }))
    }))
}

#[derive(Default)]
struct SchemaFields<'a> {
    any_of: Option<&'a str>,
    kind: Option<&'a str>,
    enumeration: Option<&'a str>,
    properties: Option<&'a str>,
    items: Option<&'a str>,
}

enum SchemaPass {
    Validate,
    Render,
}

impl<'a> SchemaFields<'a> {
    fn read(raw: &'a str, depth: usize, pass: SchemaPass) -> Result<Self> {
        let mut fields = Self::default();
        for member in members(raw, depth)? {
            let (key, value) = member?;
            match key {
                r#""anyOf""# => fields.any_of = Some(value),
                r#""type""# => fields.kind = Some(value),
                r#""enum""# => fields.enumeration = Some(value),
                r#""properties""# => fields.properties = Some(value),
                r#""items""# => fields.items = Some(value),
                r#""description""# | r#""required""# | r#""additionalProperties""# => {}
                _ if matches!(pass, SchemaPass::Validate) => return Err(MojoError::InvalidInput),
                _ => {}
            }
        }
        Ok(fields)
    }

    fn kind(&self) -> Result<SchemaKind<'a>> {
        if let Some(choices) = self.any_of {
            return Ok(SchemaKind::AnyOf(choices));
        }
        match self.kind {
            None | Some(r#""object""#) => Ok(SchemaKind::Object(self.properties)),
            Some(r#""array""#) => self
                .items
                .map(SchemaKind::Array)
                .ok_or(MojoError::InvalidInput),
            Some(r#""string""# | r#""number""# | r#""integer""# | r#""boolean""#) => {
                Ok(SchemaKind::Scalar)
            }
            _ => Err(MojoError::InvalidInput),
        }
    }
}

enum SchemaKind<'a> {
    AnyOf(&'a str),
    Object(Option<&'a str>),
    Array(&'a str),
    Scalar,
}

fn validate(raw: &str, depth: usize) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(MojoError::InvalidInput);
    }
    let fields = SchemaFields::read(raw, depth, SchemaPass::Validate)?;
    if fields.any_of.is_none()
        && fields
            .enumeration
            .is_some_and(|value| !value.starts_with('['))
    {
        return Err(MojoError::InvalidInput);
    }
    match fields.kind()? {
        SchemaKind::AnyOf(choices) => {
            for choice in entries(choices, depth + 1)? {
                validate(choice?, depth + 1)?;
            }
        }
        SchemaKind::Object(Some(properties)) => {
            for member in members(properties, depth + 1)? {
                validate(member?.1, depth + 1)?;
            }
        }
        SchemaKind::Array(items) => validate(items, depth + 1)?,
        SchemaKind::Object(None) | SchemaKind::Scalar => {}
    }
    Ok(())
}

struct SchemaOutput {
    text: String,
    capacity: usize,
}

impl SchemaOutput {
    fn append(&mut self, chunks: &[&str]) -> Result<()> {
        let len = chunks.iter().map(|chunk| chunk.len()).sum::<usize>();
        if len > self.capacity - self.text.len() {
            return Err(MojoError::Capacity);
        }
        self.text
            .try_reserve(len)
            .map_err(|_| MojoError::Capacity)?;
        for chunk in chunks {
            self.text.push_str(chunk);
        }
        Ok(())
    }
}

fn write_object(
    raw: &str,
    properties: Option<&str>,
    output: &mut SchemaOutput,
    depth: usize,
) -> Result<()> {
    output.append(&[r#"{"type":"object""#])?;
    for member in members(raw, 0)? {
        let (key, value) = member?;
        if !matches!(
            key,
            r#""type""# | r#""properties""# | r#""required""# | r#""additionalProperties""#
        ) {
            output.append(&[",", key, ":", value])?;
        }
    }

    output.append(&[r#","properties":{"#])?;
    if let Some(properties) = properties {
        for (index, member) in members(properties, depth + 2)?.enumerate() {
            let (key, schema) = member?;
            output.append(&[if index == 0 { "" } else { "," }, key, ":"])?;
            write_schema(schema, output, depth + 2)?;
        }
    }
    output.append(&[r#"},"required":["#])?;
    if let Some(properties) = properties {
        for (index, member) in members(properties, 0)?.enumerate() {
            output.append(&[if index == 0 { "" } else { "," }, member?.0])?;
        }
    }
    output.append(&[r#"],"additionalProperties":false}"#])
}

fn write_schema(raw: &str, output: &mut SchemaOutput, depth: usize) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(MojoError::InvalidInput);
    }
    let kind = SchemaFields::read(raw, 0, SchemaPass::Render)?.kind()?;
    if let SchemaKind::Object(properties) = kind {
        if properties.is_some_and(|properties| !properties.starts_with('{')) {
            return Err(MojoError::InvalidInput);
        }
        return write_object(raw, properties, output, depth);
    }

    output.append(&["{"])?;
    for (index, member) in members(raw, 0)?.enumerate() {
        let (key, value) = member?;
        output.append(&[if index == 0 { "" } else { "," }, key, ":"])?;
        match (&kind, key) {
            (SchemaKind::AnyOf(_), r#""anyOf""#) => {
                output.append(&["["])?;
                for (index, choice) in entries(value, 1)?.enumerate() {
                    if index > 0 {
                        output.append(&[","])?;
                    }
                    write_schema(choice?, output, 1)?;
                }
                output.append(&["]"])?;
            }
            (SchemaKind::Array(_), r#""items""#) => write_schema(value, output, depth + 1)?,
            _ => output.append(&[value])?,
        }
    }
    output.append(&["}"])
}

/// Normalizes a bounded schema embedded verbatim in a parsed tool.
pub(crate) fn normalize(raw: &str, capacity: usize) -> Result<String> {
    if raw.len() > DEEPSEEK_KERNEL_MAX_BYTES {
        return Err(MojoError::InvalidInput);
    }
    validate(raw, 0)?;
    let mut output = SchemaOutput {
        text: String::new(),
        capacity,
    };
    write_schema(raw, &mut output, 0)?;
    Ok(output.text)
}

/// The standalone codec additionally requires a complete JSON fragment.
pub(crate) fn normalize_standalone(raw: &str, capacity: usize) -> Result<Vec<u8>> {
    let raw = space(raw);
    if !scan_value(raw.as_bytes(), 0).is_some_and(|tail| tail.is_empty()) {
        return Err(MojoError::InvalidInput);
    }
    normalize(raw, capacity).map(String::into_bytes)
}
