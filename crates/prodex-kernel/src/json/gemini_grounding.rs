use std::collections::HashSet;

use super::{JsonKind, JsonNode, tree::JsonTree};
use crate::{KernelError, json_scan::output::JsonOutput};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum GeminiGroundingOperation {
    CitationText = 0,
    WebSearchCall = 1,
}

pub fn gemini_grounding(
    nodes: &[JsonNode<'_>],
    raw: &str,
    operation: GeminiGroundingOperation,
    response_id: Option<&str>,
) -> Result<Vec<u8>, KernelError> {
    let tree = JsonTree::new(nodes, raw)?;
    let response_id = response_id.unwrap_or_default();
    let capacity = raw
        .len()
        .checked_mul(6)
        .and_then(|value| value.checked_add(response_id.len().saturating_mul(2)))
        .and_then(|value| value.checked_add(512))
        .ok_or(KernelError::InvalidInput)?;
    let mut output = JsonOutput::new(capacity);
    let candidate = array_children(&tree, tree.field(0, &["candidates"])).next();
    let result = match (candidate, operation) {
        (Some(candidate), GeminiGroundingOperation::CitationText) => {
            write_citations(&mut output, &tree, candidate)
        }
        (Some(candidate), GeminiGroundingOperation::WebSearchCall) => {
            write_web_search(&mut output, &tree, candidate, response_id)
        }
        (None, _) => output.append(b"null"),
    };
    output.finish(result)
}

fn array_children<'a>(
    tree: &'a JsonTree<'_>,
    index: Option<usize>,
) -> impl Iterator<Item = usize> + 'a {
    index
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Array))
        .into_iter()
        .flat_map(move |index| tree.children(index))
}

fn string_at<'a>(tree: &JsonTree<'a>, index: usize) -> Option<&'a str> {
    let node = &tree.nodes[index];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn nonblank(value: &str) -> Option<&str> {
    (!value.trim().is_empty()).then_some(value)
}

fn nonblank_field<'a>(tree: &JsonTree<'a>, index: usize, key: &str) -> Option<&'a str> {
    nonblank(string_at(tree, tree.field(index, &[key])?)?)
}

struct CitationLine<'a> {
    title: Option<&'a str>,
    uri: &'a str,
}

impl CitationLine<'_> {
    // Compare the rendered line, including when an untitled URI matches a titled line.
    fn bytes(&self) -> impl Iterator<Item = u8> + '_ {
        self.title
            .map(|title| [b"(".as_slice(), title.as_bytes(), b") ".as_slice()])
            .into_iter()
            .flatten()
            .flat_map(|part| part.iter().copied())
            .chain(self.uri.bytes())
    }

    fn write(&self, output: &mut JsonOutput) -> Result<(), KernelError> {
        if let Some(title) = self.title {
            output.append(b"(")?;
            output.escaped(title)?;
            output.append(b") ")?;
        }
        output.escaped(self.uri)
    }
}

fn write_citations(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    candidate: usize,
) -> Result<(), KernelError> {
    if nonblank_field(tree, candidate, "finishReason").is_none() {
        return output.append(b"null");
    }
    let citations = tree
        .field(candidate, &["citationMetadata"])
        .and_then(|metadata| tree.field(metadata, &["citations"]));
    let mut lines: Vec<_> = array_children(tree, citations)
        .filter_map(|citation| {
            Some(CitationLine {
                uri: nonblank_field(tree, citation, "uri")?,
                title: nonblank_field(tree, citation, "title"),
            })
        })
        .collect();
    lines.sort_unstable_by(|left, right| left.bytes().cmp(right.bytes()));
    lines.dedup_by(|left, right| left.bytes().eq(right.bytes()));
    let Some((first, rest)) = lines.split_first() else {
        return output.append(b"null");
    };
    output.append(br#""Citations:\n"#)?;
    first.write(output)?;
    for line in rest {
        output.append(br#"\n"#)?;
        line.write(output)?;
    }
    output.append(b"\"")
}

fn source_rows<'a>(
    tree: &'a JsonTree<'_>,
    candidate: usize,
    grounding: Option<usize>,
) -> impl Iterator<Item = usize> + 'a {
    let chunks = grounding.and_then(|metadata| tree.field(metadata, &["groundingChunks"]));
    let citations = tree
        .field(candidate, &["citationMetadata"])
        .and_then(|metadata| tree.field(metadata, &["citations", "citationSources"]));
    let url_context = tree
        .field(candidate, &["urlContextMetadata"])
        .and_then(|metadata| tree.field(metadata, &["urlMetadata", "url_metadata"]));
    array_children(tree, chunks)
        .flat_map(move |chunk| {
            [
                tree.field(chunk, &["web"]),
                tree.field(chunk, &["retrievedContext"]),
            ]
            .into_iter()
            .flatten()
        })
        .chain(array_children(tree, citations))
        .chain(array_children(tree, url_context))
}

fn source_url<'a>(tree: &JsonTree<'a>, source: usize) -> Option<&'a str> {
    // The first string alias wins, including when it is blank.
    ["uri", "url", "retrievedUrl", "retrieved_url"]
        .into_iter()
        .find_map(|key| string_at(tree, tree.field(source, &[key])?))
        .and_then(nonblank)
}

fn write_sources<'a>(
    output: &mut JsonOutput,
    tree: &JsonTree<'a>,
    sources: impl Iterator<Item = (usize, &'a str)>,
) -> Result<(), KernelError> {
    output.append(br#","sources":["#)?;
    let start = output.position();
    let mut seen = HashSet::new();
    for (source, url) in sources {
        if !seen.insert(url) {
            continue;
        }
        output.separator(start)?;
        output.append(br#"{"type":"url","url":"#)?;
        output.quoted(url)?;
        if let Some(title) = nonblank_field(tree, source, "title") {
            output.append(br#","title":"#)?;
            output.quoted(title)?;
        }
        if let Some(status) = tree
            .field(
                source,
                &["urlRetrievalStatus", "url_retrieval_status", "status"],
            )
            .filter(|&status| !matches!(tree.nodes[status].kind, JsonKind::Null))
        {
            output.append(br#","status":"#)?;
            output.append(tree.raw_value(status).as_bytes())?;
        }
        output.append(b"}")?;
    }
    output.append(b"]")
}

fn write_web_search(
    output: &mut JsonOutput,
    tree: &JsonTree<'_>,
    candidate: usize,
    response_id: &str,
) -> Result<(), KernelError> {
    let grounding = tree.field(candidate, &["groundingMetadata"]);
    let query_array = grounding.and_then(|metadata| tree.field(metadata, &["webSearchQueries"]));
    let mut queries = array_children(tree, query_array)
        .filter_map(|index| string_at(tree, index))
        .peekable();
    let mut sources = source_rows(tree, candidate, grounding)
        .filter_map(|source| Some((source, source_url(tree, source)?)))
        .peekable();
    let url = if queries.peek().is_some() {
        None
    } else if let Some(&(_, url)) = sources.peek() {
        Some(url)
    } else {
        return output.append(b"null");
    };

    output.append(br#"{"type":"web_search_call","id":"ws_"#)?;
    output.escaped(response_id)?;
    output.append(br#"","status":"completed","action":"#)?;
    if let Some(url) = url {
        output.append(br#"{"type":"open_page","url":"#)?;
        output.quoted(url)?;
    } else {
        output.append(br#"{"type":"search","queries":["#)?;
        let start = output.position();
        for query in queries {
            output.separator(start)?;
            output.quoted(query)?;
        }
        output.append(b"]")?;
    }
    write_sources(output, tree, sources)?;
    output.append(b"}}")
}
