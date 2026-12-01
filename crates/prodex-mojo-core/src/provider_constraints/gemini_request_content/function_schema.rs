use crate::MojoError::{self, Capacity, InvalidInput};
use crate::json_scan::{
    MAX_DEPTH, consume_literal_codepoint, consume_unicode_unit,
    raw::{array_spans, last_member_span, object_spans},
    scan_value, skip_whitespace,
};

type Result<T> = std::result::Result<T, MojoError>;

pub(super) fn sanitize(raw: &[u8], capacity: usize) -> Result<Vec<u8>> {
    if !scan_value(raw, 0).is_some_and(<[u8]>::is_empty) {
        return Err(InvalidInput);
    }
    let mut output = SchemaOutput {
        bytes: Vec::new(),
        capacity,
    };
    if let Err(error) = output.write_schema(raw, 0, false) {
        return Err(if output.bytes.len() == capacity {
            Capacity
        } else {
            error
        });
    }
    Ok(output.bytes)
}

#[derive(Default)]
struct SchemaFields<'a> {
    kind: Option<&'a [u8]>,
    description: Option<&'a [u8]>,
    format: Option<&'a [u8]>,
    choices: Option<&'a [u8]>,
    properties: Option<&'a [u8]>,
    required: Option<&'a [u8]>,
    items: Option<&'a [u8]>,
    any_of: Option<&'a [u8]>,
    one_of: Option<&'a [u8]>,
    all_of: Option<&'a [u8]>,
    constant: bool,
}

impl<'a> SchemaFields<'a> {
    fn parse(raw: &'a [u8]) -> Result<Self> {
        let mut fields = Self::default();
        for member in object_spans(raw, 0)? {
            let (key, value) = member?;
            let value = Some(&raw[value]);
            match &raw[key] {
                b"\"type\"" => fields.kind = value,
                b"\"description\"" => fields.description = value,
                b"\"format\"" => fields.format = value,
                b"\"enum\"" => fields.choices = value,
                b"\"properties\"" => fields.properties = value,
                b"\"required\"" => fields.required = value,
                b"\"items\"" => fields.items = value,
                b"\"anyOf\"" => fields.any_of = value,
                b"\"oneOf\"" => fields.one_of = value,
                b"\"allOf\"" => fields.all_of = value,
                b"\"const\"" => fields.constant = true,
                _ => {}
            }
        }
        Ok(fields)
    }

    fn kind_and_nullable(&self) -> Result<(Option<&'static [u8]>, bool)> {
        const TYPES: &[&[u8]] = &[
            b"\"object\"",
            b"\"array\"",
            b"\"string\"",
            b"\"integer\"",
            b"\"number\"",
            b"\"boolean\"",
        ];
        fn supported(raw: &[u8]) -> Option<&'static [u8]> {
            TYPES
                .iter()
                .copied()
                .find(|kind| kind.eq_ignore_ascii_case(raw))
        }
        let mut nullable = false;
        let mut kind = None;
        if let Some(raw) = self.kind {
            if raw.starts_with(b"[") {
                for item in array_spans(raw, 0)? {
                    let item = &raw[item?];
                    if item == b"\"null\"" {
                        nullable = true;
                    } else if kind.is_none() {
                        kind = supported(item);
                    }
                }
            } else {
                kind = supported(raw);
            }
        }
        let inferred: Option<&[u8]> = if self.properties.is_some() {
            Some(b"\"object\"")
        } else if self.items.is_some() {
            Some(b"\"array\"")
        } else if self.choices.is_some() || self.constant {
            Some(b"\"string\"")
        } else {
            None
        };
        Ok((kind.or(inferred), nullable))
    }
}

fn nonempty_array(raw: Option<&[u8]>) -> Option<&[u8]> {
    raw.filter(|raw| raw.starts_with(b"[") && !skip_whitespace(&raw[1..]).starts_with(b"]"))
}

fn sole_alternative(raw: &[u8], depth: usize) -> Result<Option<(&[u8], bool)>> {
    let mut survivor = None;
    let mut count = 0;
    let mut nullable = false;
    for item in array_spans(raw, depth)? {
        let item = &raw[item?];
        let is_null =
            last_member_span(item, b"type").is_some_and(|kind| &item[kind] == b"\"null\"");
        if is_null {
            nullable = true;
        } else {
            survivor = Some(item);
            count += 1;
        }
    }
    Ok(survivor.filter(|_| count == 1).map(|item| (item, nullable)))
}

fn has_non_space(token: &[u8]) -> bool {
    let Some(mut raw) = token
        .strip_prefix(b"\"")
        .and_then(|raw| raw.strip_suffix(b"\""))
    else {
        return false;
    };
    while let Some((&first, tail)) = raw.split_first() {
        let (codepoint, rest) = if first == b'\\' {
            match tail.split_first() {
                Some((b'n' | b't' | b'r' | b'f', rest)) => {
                    raw = rest;
                    continue;
                }
                Some((b'u', hex)) => {
                    let Some((value, rest)) = consume_unicode_unit(hex) else {
                        return true;
                    };
                    (u32::from(value), rest)
                }
                _ => return true,
            }
        } else {
            let Some(decoded) = consume_literal_codepoint(raw) else {
                return true;
            };
            decoded
        };
        if !matches!(codepoint, 28..=31)
            && !char::from_u32(codepoint).is_some_and(char::is_whitespace)
        {
            return true;
        }
        raw = rest;
    }
    false
}

struct SchemaOutput {
    bytes: Vec<u8>,
    capacity: usize,
}

impl SchemaOutput {
    fn append(&mut self, value: &[u8]) -> Result<()> {
        if value.len() > self.capacity - self.bytes.len() {
            return Err(Capacity);
        }
        self.bytes.extend_from_slice(value);
        Ok(())
    }

    fn separator(&mut self, start: usize) -> Result<()> {
        if self.bytes.len() != start {
            self.append(b",")?;
        }
        Ok(())
    }

    fn field(&mut self, start: usize, key: &[u8]) -> Result<()> {
        self.separator(start)?;
        self.append(key)
    }

    fn string_list(
        &mut self,
        start: usize,
        key: &[u8],
        items: Option<&[u8]>,
        non_blank: bool,
    ) -> Result<()> {
        let Some(items) = items.filter(|items| items.starts_with(b"[")) else {
            return Ok(());
        };
        let mut array_start = None;
        for item in array_spans(items, 0)? {
            let item = &items[item?];
            if !item.starts_with(b"\"") || (non_blank && !has_non_space(item)) {
                continue;
            }
            if let Some(array_start) = array_start {
                self.separator(array_start)?;
            } else {
                self.field(start, key)?;
                self.append(b"[")?;
                array_start = Some(self.bytes.len());
            }
            self.append(item)?;
        }
        if array_start.is_some() {
            self.append(b"]")?;
        }
        Ok(())
    }

    fn write_schema(&mut self, raw: &[u8], depth: usize, force_nullable: bool) -> Result<()> {
        if depth > MAX_DEPTH || raw.is_empty() {
            return Err(InvalidInput);
        }
        if !raw.starts_with(b"{") {
            return self.append(b"{\"type\":\"object\"}");
        }
        let fields = SchemaFields::parse(raw)?;
        let any_of = nonempty_array(fields.any_of);
        let one_of = nonempty_array(fields.one_of);
        let all_of = nonempty_array(fields.all_of);
        if let Some(union) = any_of.or(one_of)
            && let Some((alternative, nullable)) = sole_alternative(union, depth + 1)?
        {
            return self.write_schema(alternative, depth + 1, force_nullable || nullable);
        }

        let (kind, nullable) = fields.kind_and_nullable()?;
        self.append(b"{")?;
        let start = self.bytes.len();
        if let Some(kind) = kind {
            self.field(start, b"\"type\":")?;
            self.append(kind)?;
        }
        if nullable || force_nullable {
            self.field(start, b"\"nullable\":true")?;
        }
        for (key, value) in [
            (b"\"description\":".as_slice(), fields.description),
            (b"\"format\":".as_slice(), fields.format),
        ] {
            if let Some(value) = value.filter(|value| has_non_space(value)) {
                self.field(start, key)?;
                self.append(value)?;
            }
        }
        self.string_list(start, b"\"enum\":", fields.choices, false)?;
        if let Some(properties) = fields
            .properties
            .filter(|properties| properties.starts_with(b"{"))
        {
            self.field(start, b"\"properties\":{")?;
            let object_start = self.bytes.len();
            for member in object_spans(properties, depth + 2)? {
                let (key, value) = member?;
                self.field(object_start, &properties[key])?;
                self.append(b":")?;
                self.write_schema(&properties[value], depth + 2, false)?;
            }
            self.append(b"}")?;
        }
        self.string_list(start, b"\"required\":", fields.required, true)?;
        if let Some(items) = fields.items {
            self.field(start, b"\"items\":")?;
            self.write_schema(items, depth + 1, false)?;
        }
        for (key, alternatives) in [
            (b"\"anyOf\":[".as_slice(), any_of),
            (b"\"oneOf\":[".as_slice(), one_of),
            (b"\"allOf\":[".as_slice(), all_of),
        ] {
            if let Some(alternatives) = alternatives {
                self.field(start, key)?;
                let array_start = self.bytes.len();
                for item in array_spans(alternatives, depth + 2)? {
                    let item = &alternatives[item?];
                    self.separator(array_start)?;
                    self.write_schema(item, depth + 2, false)?;
                }
                self.append(b"]")?;
            }
        }
        if kind.is_none() && any_of.is_none() && one_of.is_none() && all_of.is_none() {
            self.field(start, b"\"type\":\"object\"")?;
        }
        self.append(b"}")
    }
}
